// One tooltip shows at a time, whichever kind drew it (a chip's, Tip.tsx; a control's, kit/Tooltip.tsx), and Esc closes that one before
// anything under it (t-12311).

export interface TipOwner {
  /** Whether keyboard focus holds it open. */
  focused: () => boolean;
  show: () => void;
  close: () => void;
}

let open: TipOwner | undefined;
// A hover can cover the tooltip of the label the keyboard is on: that one comes back when the pointer leaves, not after a scroll or a
// press elsewhere, which close both.
let covered: TipOwner | undefined;

/** `owner` is about to show: any other tooltip closes. */
export function claimTip(owner: TipOwner): void {
  if (open === owner) return;
  if (open?.focused()) covered = open;
  open?.close();
  open = owner;
}

/** `owner` closed, or went away. */
export function releaseTip(owner: TipOwner): void {
  if (covered === owner) covered = undefined;
  if (open === owner) { open = undefined; covered = undefined; }
}

/** The pointer left `owner`, which nothing holds open now: it closes, and the one it covered shows again while the keyboard is still there. */
export function leaveTip(owner: TipOwner): void {
  if (open !== owner) return;
  const back = covered;
  releaseTip(owner);
  owner.close();
  if (back?.focused()) back.show();
}

// Esc typed into a terminal is always the program's, and one typed into a text field is the field's unless a dialog around it would take
// it: a mouse resting on a label must not eat the key that stops an agent.
function typing(at: EventTarget | null): boolean {
  if (!(at instanceof Element)) return false;
  if (at.closest('.xterm')) return true;
  return !!at.closest('input, textarea, select, [contenteditable]:not([contenteditable="false"])') && !at.closest('[role="dialog"], [role="alertdialog"]');
}

function onKey(e: KeyboardEvent): void {
  if (!open || e.key !== 'Escape' || e.isComposing) return;
  const owner = open;
  const passes = !owner.focused() && typing(e.target);
  releaseTip(owner);
  owner.close();
  if (passes) return;
  e.preventDefault();
  e.stopPropagation(); // others on the window still hear it (a key chord is cancelled); a menu skips a key that is already handled
}

// One listener from the moment this loads, on the window: before a dialog's on the document, and before a menu's on the window, which is
// added when the menu opens.
if (typeof window !== 'undefined') window.addEventListener('keydown', onKey, true);
