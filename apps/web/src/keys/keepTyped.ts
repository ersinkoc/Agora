// A field never loses what was just typed (t-18744). React draws the page between the browser's `input` event and its own listener for it
// when an answer of a machine ends in that moment: it writes the field's old value back, then finds nothing changed and tells nobody.
// One way for every field: the window hears the event first and notes what the field says; the field itself hears it before React does,
// wherever React listens (the page, or the place a dialog is drawn in), and gets its words back if the old ones stand there again. React
// then finds them as it always does. A field the program changed to something else meanwhile, such as a message just sent, stays as it is.
// What was noted goes with the event.

type Field = HTMLInputElement | HTMLTextAreaElement;
const isField = (el: EventTarget | null): el is Field => el instanceof HTMLInputElement || el instanceof HTMLTextAreaElement;

/** Call it before any other listener for `input`. It gives back what ends it. */
export function keepTyped(target: Window): () => void {
  let typed: { field: Field; value: string; old: string | undefined; from: number | null; to: number | null } | undefined;
  const forget = () => { typed = undefined; };
  const back = () => {
    const was = typed;
    forget();
    if (!was || was.field.value === was.value || (was.old !== undefined && was.field.value !== was.old)) return;
    // Past React's own record of the value, which is how it finds a change.
    const proto = was.field instanceof HTMLTextAreaElement ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
    Object.getOwnPropertyDescriptor(proto, 'value')?.set?.call(was.field, was.value);
    if (was.from !== null) was.field.setSelectionRange(was.from, was.to);
  };
  const hear = (event: Event) => {
    const field = event.target;
    // Letters still being put together (an input method, a phone's suggestions) belong to the keyboard: a value written back then ends its
    // word and doubles the letters.
    if (!isField(field) || field.type === 'file' || (event as InputEvent).isComposing) return;
    // React writes each value it draws into `defaultValue` too, except in a number that has the focus.
    typed = { field, value: field.value, old: field.type === 'number' ? undefined : field.defaultValue, from: field.selectionStart, to: field.selectionEnd };
    field.addEventListener('input', back, { once: true });
    setTimeout(forget); // an event that somebody stopped on its way
  };
  target.addEventListener('input', hear, true);
  return () => target.removeEventListener('input', hear, true);
}
