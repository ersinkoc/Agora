// t-5807: the lines of the Map's Team tab, from the cards' measured boxes (relative to the graph's area). Pure: the same boxes give the
// same lines. The owner's line goes down to the leader. The leader's (or, without one, the owner's) goes down to a bus over the first row
// of role columns; columns that wrap to further rows get their own bus in the gap above them, reached by a rail down the leftmost column's
// own line (in its padding, beside its cards), so the left side reads as one line with elbows and no line runs behind a card. Each column
// has one line from its bus down its left edge, past its heading, with a tick into each card.
export interface Box { x: number; y: number; w: number; h: number }
export interface Edge { key: string; d: string }

const r = (n: number) => Math.round(n * 2) / 2;
const midX = (b: Box) => b.x + b.w / 2;
const bottom = (b: Box) => b.y + b.h;
/** Where a column's line runs: just inside its heading's start. */
export const SPINE_INSET = 6;
/** How far into a card its tick lands: on its first line, however tall the card is. */
const TICK_DROP = 20;

export function teamEdges({ owner, leader, columns }: { owner?: Box; leader?: Box; columns: readonly { head: Box; cards: readonly Box[] }[] }): Edge[] {
  const edges: Edge[] = [];
  const top = leader ?? owner;
  if (owner && leader) edges.push({ key: 'owner', d: `M${r(midX(owner))} ${r(bottom(owner))}V${r(leader.y)}` });
  if (!top || columns.length === 0) return edges;
  // Rows of columns, top to bottom: a heading starts a new row when it sits lower than the row's first heading.
  const rows: { y: number; columns: number[] }[] = [];
  for (const [i, column] of columns.entries()) {
    const row = rows.find((row) => Math.abs(row.y - column.head.y) < 4);
    if (row) row.columns.push(i); else rows.push({ y: column.head.y, columns: [i] });
  }
  rows.sort((a, b) => a.y - b.y);
  const spine = (i: number) => r(columns[i]!.head.x + SPINE_INSET);
  // agent-227's visual review: a rail of its own beside the first column's line read as a doubled line, so the rail is that line.
  const railX = r(Math.min(...columns.map((c) => c.head.x)) + SPINE_INSET);
  const busYs = rows.map((row, k) => r(k === 0 ? (bottom(top) + row.y) / 2 : row.y - 16));
  const wrapped = rows.length > 1;
  for (const [k, row] of rows.entries()) {
    const xs = row.columns.map(spine);
    const from = k === 0 ? r(midX(top)) : railX;
    const left = Math.min(from, ...xs, ...(k === 0 && wrapped ? [railX] : []));
    const right = Math.max(from, ...xs);
    if (k === 0) edges.push({ key: 'trunk', d: `M${from} ${r(bottom(top))}V${busYs[0]}` });
    // A wrapped row whose only column sits on the rail needs no bus: the rail turns straight into its line.
    if (right > left) edges.push({ key: `bus:${k}`, d: `M${left} ${busYs[k]}H${right}` });
  }
  if (wrapped) edges.push({ key: 'rail', d: `M${railX} ${busYs[0]}V${busYs[busYs.length - 1]}` });
  for (const [k, row] of rows.entries()) {
    for (const i of row.columns) {
      const column = columns[i]!;
      const x = spine(i);
      const last = column.cards[column.cards.length - 1];
      const end = last ? last.y + Math.min(last.h, TICK_DROP * 2) / 2 : bottom(column.head);
      edges.push({ key: `col:${i}`, d: `M${x} ${busYs[k]}V${r(end)}` });
      for (const [j, card] of column.cards.entries()) {
        edges.push({ key: `tick:${i}:${j}`, d: `M${x} ${r(card.y + Math.min(card.h, TICK_DROP * 2) / 2)}H${r(card.x)}` });
      }
    }
  }
  return edges;
}
