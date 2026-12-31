// @vitest-environment jsdom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { expect, it } from 'vitest';
import { ExplorerRows } from './ExplorerRows';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const items = Array.from({ length: 36 }, (_, i) => ({ id: `row-${i}`, family: i === 11 || i === 12 }));
function show(windowed: boolean) {
  const host = document.createElement('div'); document.body.append(host);
  const root = createRoot(host);
  act(() => root.render(<ExplorerRows items={items} idOf={item => item.id} renderRow={item => <li data-row={item.id}>{item.id}</li>}
    columns={3} fullRow={item => item.family} sizeOf={item => item.family ? 5 : 1} viewport={null} windowed={windowed}
    current="row-12" kept={['row-0', 'row-25']} />));
  return { host, close: () => { act(() => root.unmount()); host.remove(); } };
}

it('gives a family the whole row and continues ordinary tiles after it across a chunk boundary', () => {
  const { host, close } = show(false);
  try {
    const row = (n: number) => host.querySelector<HTMLElement>(`[data-row="row-${n}"]`)!;
    expect(row(11).style.gridColumn).toBe('1 / -1');
    expect(row(11).style.gridRow).toBe('5');
    expect(row(12).style.gridColumn).toBe('1 / -1');
    expect(row(12).style.gridRow).toBe('6');
    expect([row(13).style.gridRow, row(13).style.gridColumn]).toEqual(['7', '1']);
    expect([row(24).style.gridRow, row(24).style.gridColumn]).toEqual(['10', '3']);
    expect([row(25).style.gridRow, row(25).style.gridColumn]).toEqual(['11', '1']);
    expect([...host.querySelectorAll<HTMLElement>('[data-row]')].map(el => el.dataset.row)).toEqual(items.map(item => item.id));
  } finally { close(); }
});

it('sizes visible spacer tracks by grid rows while estimating the taller family content separately', () => {
  const { host, close } = show(true);
  try {
    const spacers = [...host.querySelectorAll<HTMLElement>('[data-explorer-spacer]')];
    expect(spacers.map(el => el.style.gridRow)).toEqual(['1 / span 5', '6 / span 5', '11 / span 4']);
    expect(spacers.map(el => el.dataset.windowRows)).toEqual(['9', '9', '4']);
    expect(host.querySelectorAll('[data-row]')).toHaveLength(36);
  } finally { close(); }
});
