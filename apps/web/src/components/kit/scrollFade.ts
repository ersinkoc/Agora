// React callback refs. Watch the contents too: opening the setup steps can leave the capped box the same size.
function watch(el: HTMLElement, horizontal: boolean) {
  const measure = () => {
    // scrollLeft is negative in RTL.
    const from = horizontal ? Math.abs(el.scrollLeft) : el.scrollTop;
    const range = horizontal ? el.scrollWidth - el.clientWidth : el.scrollHeight - el.clientHeight;
    el.toggleAttribute('data-fade-start', horizontal && from > 1);
    el.toggleAttribute('data-fade-end', from < range - 1);
  };
  measure();
  el.addEventListener('scroll', measure);
  const observer = typeof ResizeObserver === 'undefined' ? undefined : new ResizeObserver(measure);
  // Tools can appear or disappear while the agent runs, without changing the row's own width.
  const observeSizes = () => {
    observer?.disconnect();
    observer?.observe(el);
    for (const child of el.children) observer?.observe(child);
  };
  observeSizes();
  const tools = horizontal ? new MutationObserver(observeSizes) : undefined;
  tools?.observe(el, { childList: true });
  return () => {
    observer?.disconnect();
    tools?.disconnect();
    el.removeEventListener('scroll', measure);
    el.removeAttribute('data-fade-start');
    el.removeAttribute('data-fade-end');
  };
}

export const fadeTools = (el: HTMLElement | null) => el ? watch(el, true) : undefined;
export const fadeSetup = (el: HTMLElement | null) => el ? watch(el, false) : undefined;
