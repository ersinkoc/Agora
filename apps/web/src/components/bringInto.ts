const EDGE = 8;

/** Scrolls `box`, and only it, until `place` is in sight in it; not at all when it is already. `sideways` false: up and down only. */
export function bringInto(box: HTMLElement, place: DOMRect, sideways = true): void {
  const view = box.getBoundingClientRect();
  const by = (at: number, size: number, room: number) => (at < EDGE || at + size > room - EDGE ? at - Math.max(EDGE, (room - size) / 2) : 0);
  box.scrollTop += by(place.top - view.top - box.clientTop, place.height, box.clientHeight);
  if (sideways) box.scrollLeft += by(place.left - view.left - box.clientLeft, place.width, box.clientWidth);
}
