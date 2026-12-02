// A terminal answers some of the program's questions on its own: where the cursor is, what kind of terminal it is, whether it has
// the focus. xterm.js sends those answers through the same `onData` as the keys a person presses. They are not the person typing, so
// they must never raise the question "Allow typing on this machine?" (a viewer clicking through agents got it, follow-ups t-679):
// without a typing grant the machine refuses them and nothing is asked; with one they are sent as before.

/** Whether `data` is one of the terminal's own automatic replies, never a key or a paste. A sequence a key could also make (a CPR of
 *  `1;n R`, which is also a modified F3) counts as a key, so the question still comes for a real key. */
export function isTerminalReply(data: string): boolean {
  return REPLIES.some((re) => re.test(data));
}

const REPLIES: readonly RegExp[] = [
  // Focus in and out (DECSET 1004).
  /^\x1b\[[IO]$/,
  // Primary, secondary and tertiary device attributes (DA1 `?…c`, DA2 `>…c`, DA3 `P!|…ST`).
  /^\x1b\[\?[\d;]*c$/,
  /^\x1b\[>[\d;]*c$/,
  /^\x1bP!\|[0-9A-Fa-f]*\x1b\\$/,
  // Device status: OK (`0n`), and the cursor position report (`row;col R`) unless it reads as a modified F3 (`1;2R` … `1;16R`).
  /^\x1b\[0n$/,
  /^\x1b\[\??(?!1;(?:[2-9]|1[0-6])R$)\d+;\d+R$/,
  // Mode reports (DECRQM answers, `…$y`), window size and position reports (`CSI 4|8|3 ; … t`).
  /^\x1b\[\??\d+;\d+\$y$/,
  /^\x1b\[[348];\d+;\d+t$/,
  // Colour and palette answers (OSC 4/10/11/12 … rgb:…), ending in BEL or ST.
  /^\x1b\](?:4;\d+|1[0-2]);rgb:[0-9A-Fa-f/]+(?:\x07|\x1b\\)$/,
  // Status string answers (DECRQSS, `DCS 0|1 $ r … ST`) and the terminal's name (XTVERSION, `DCS > | … ST`).
  /^\x1bP[01]\$r[^\x1b]*\x1b\\$/,
  /^\x1bP>\|[^\x1b]*\x1b\\$/,
];
