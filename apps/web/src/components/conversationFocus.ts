// React detaches refs before removing the DOM. Check ownership then, but wait for the
// commit to finish before looking for the next request. Never override a new focus.
export function onButtonRemoval(container: HTMLElement, target: () => HTMLElement | null) {
  const button = document.activeElement;
  if (!(button instanceof HTMLButtonElement) || !container.contains(button)) return;
  // A tap can focus the button too. Moving that focus to the composer would open the soft keyboard.
  if (!button.matches(':focus-visible')) return;
  queueMicrotask(() => {
    if (!button.isConnected && document.activeElement === document.body) target()?.focus();
  });
}

export function onRequestRemoval(request: HTMLElement) {
  const scope = request.closest('[data-chat-pane], .phone');
  const pane = scope?.querySelector('[data-chat-pane]') ?? scope;
  if (!scope || !pane?.matches('[data-chat-pane]')) return;
  onButtonRemoval(request, () => {
    if (!pane.isConnected) return null;
    // Focus the card itself. A second Enter must never answer another request.
    return scope.querySelector<HTMLElement>('[data-pinned-request], .phone-asks [id^="phone-ask-"]')
      ?? pane.querySelector<HTMLTextAreaElement>('form textarea');
  });
}
