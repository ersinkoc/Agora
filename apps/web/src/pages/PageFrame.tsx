import { PublicReach } from '../components/SignedIn';
import { ThemePicker } from '../components/ThemePicker';
import { HeaderLinks } from '../components/HeaderLinks';
import { Icon } from '../components/Icon';
import { useContext, useLayoutEffect, useRef, type ReactNode } from 'react';
import { t } from '../i18n';
import { InPhonePlaces, PhoneLinkRow, PhoneMoreLink, PhonePageScroll, usePhone, useVisibleHeight } from '../phone/PhoneFrame';
import { PhoneNoticeSpace } from '../components/phoneNoticeContext';
import { WindowHeader } from '../shell/WindowButtons';

// Pages other than the window itself (machines, this device, audit): the same title bar, content in a readable column.
// `plainTitle`: the page draws its own heading (Settings), so the bar's title is not a second one.
// `backLabel`: where Back leads when it is not Home (a Settings section on the phone leads back to Settings' list).
// On a phone the bar is the phone's own (phone.md): Back is an icon a finger can press, named where it leads, and the title has the
// phone's title size, as on every other phone screen. The window's page links are left out there: More reaches each page.
export function PageFrame({ title, onBack, backLabel, children, wide, plainTitle, navigation }: { title: string; onBack: () => void; backLabel?: string; children: ReactNode; wide?: boolean; plainTitle?: boolean; navigation?: ReactNode }) {
  const phone = usePhone();
  const placeBar = useContext(InPhonePlaces) && phone;
  const { height, top } = useVisibleHeight(phone && !placeBar);
  const warning = useContext(PhoneLinkRow);
  const positions = useContext(PhonePageScroll), main = useRef<HTMLElement>(null);
  const address = phone && positions ? window.location.hash : '';
  const restoring = useRef(false);
  useLayoutEffect(() => {
    const node = main.current;
    if (!phone || !positions || !node) return;
    const target = positions.get(address) ?? 0;
    if (!target) { node.scrollTop = 0; return; }
    // A lazy section or fresh machine snapshot can be shorter than the saved position at first. Keep trying as its rows grow,
    // until the position is reached or the person acts. A clamped programmatic scroll must not overwrite the saved offset.
    restoring.current = true;
    let stopped = false;
    const children = new Set<Element>();
    const resize = typeof ResizeObserver === 'undefined' ? undefined : new ResizeObserver(() => restore());
    const changed = typeof MutationObserver === 'undefined' ? undefined : new MutationObserver(() => observe());
    const stop = () => {
      if (stopped) return;
      stopped = true; restoring.current = false; resize?.disconnect(); changed?.disconnect();
      for (const event of ['wheel', 'touchstart', 'pointerdown', 'keydown', 'focusin']) node.removeEventListener(event, cancel, true);
    };
    const cancel = () => { stop(); positions.set(address, node.scrollTop); };
    const restore = () => { if (!stopped) { node.scrollTop = target; if (Math.abs(node.scrollTop - target) < 1) stop(); } };
    const observe = () => {
      for (const child of children) if (!node.contains(child)) { resize?.unobserve(child); children.delete(child); }
      for (const child of node.children) if (!children.has(child)) { children.add(child); resize?.observe(child); }
      restore();
    };
    resize?.observe(node); changed?.observe(node, { childList: true });
    for (const event of ['wheel', 'touchstart', 'pointerdown', 'keydown', 'focusin']) node.addEventListener(event, cancel, { capture: true, passive: true });
    observe();
    return stop;
  }, [phone, positions, address]);
  const back = backLabel ?? t('focus-back');
  return (
    <div className={placeBar ? 'contents' : `page-frame min-h-screen bg-surface-0${phone ? ' page-frame--phone' : ''}`}
      style={phone && !placeBar && height ? { height, top } : undefined}>
      {phone ? (
        <WindowHeader className="ide-bar page-frame__phonebar sticky top-0 z-10 border-b">
          {!placeBar && <button type="button" className="phone-iconbtn" onClick={onBack} aria-label={back} title={back}><Icon name="chevron" className="size-5 rotate-180 rtl:rotate-0" /></button>}
          {plainTitle ? <span className="phone-title">{title}</span> : <h1 className="phone-title">{title}</h1>}
          <PublicReach variant="bar" />
          <ThemePicker />
          {placeBar && <PhoneMoreLink />}
        </WindowHeader>
      ) : (
        <WindowHeader className="ide-bar sticky top-0 z-10 h-10 border-b">
          <button type="button" className="ide-row w-auto flex-none text-[0.8125rem] text-muted hover:text-ink" onClick={onBack}><Icon name="chevron" className="size-3.5 rotate-180 rtl:rotate-0" />{back}</button>
          {plainTitle ? <span className="m-0 min-w-0 flex-1 truncate text-[0.8125rem] font-semibold tracking-normal">{title}</span>
            : <h1 className="m-0 min-w-0 flex-1 truncate text-[0.8125rem] font-semibold tracking-normal">{title}</h1>}
          <PublicReach variant="bar" />
          <ThemePicker />
          <HeaderLinks />
        </WindowHeader>
      )}
      {phone && navigation && <div className="phone-machine-tabs mx-auto w-full max-w-5xl">{navigation}</div>}
      {phone && warning}
      <main ref={main} onScroll={phone && positions ? (e) => {
        if (restoring.current) return;
        positions.delete(address); positions.set(address, e.currentTarget.scrollTop);
        const oldest = positions.keys().next().value;
        if (positions.size > 32 && oldest !== undefined) positions.delete(oldest);
      } : undefined} className={`mx-auto grid gap-4 px-4 ${phone && navigation ? 'pb-6' : 'py-6'} ${wide ? 'max-w-5xl' : 'max-w-3xl'}`}>{children}</main>
      {phone && !placeBar && <PhoneNoticeSpace legacy />}
    </div>
  );
}
