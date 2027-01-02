// The last net (t-19513): an error that nothing inside the window caught made React take the whole window away, without a word. It is drawn
// outside everything the window provides, so it needs only what is in by then: the words, the styles of the entry and the kit.
import { Component, useRef, type ReactNode } from 'react';
import { t } from '../i18n';
import { type DraftsAtStart, draftsAtStart, type HeldDrafts, putBackDrafts, readHeldDrafts, storeHeldDrafts } from '../net/reloadDrafts';
import { PHONE_QUERY } from '../phone/width';
import { Button, Callout } from './kit';
import { PartMissing, useReload } from './UpdatedNotice';

/** Nothing reloads by itself: a window that fails again at once says so again, and waits for the person. */
function WindowLost({ updated }: { updated: boolean }) {
  // The address itself may be what fails, at every load: the second button loads the window at Home.
  // A wide window opens the bare address at the place it was left in, which may be that one; a phone has no other address for Home.
  const at = window.matchMedia?.(PHONE_QUERY).matches ? '#/' : '#/home';
  const home = useRef(false);
  const { reload, problem, question } = useReload(() => { if (home.current) window.location.hash = at; });
  const atHome = (window.location.hash.replace(/^#?$/, '#/')) === at;
  const go = (toHome: boolean) => { home.current = toHome; reload(); };
  return <main className="signin" data-window-lost=""><section className="signin__card">
    <Callout icon={updated ? 'download' : 'warn'} title={t(updated ? 'app-updated' : 'window-lost')} alert>
      {!updated && <p className="m-0">{t('window-lost-hint')}</p>}{problem && <p role="status" className="m-0">{problem}</p>}
      <div className="mt-2 flex flex-wrap gap-2">
        <Button variant="primary" onClick={() => go(false)}>{t('app-updated-reload')}</Button>
        {!atHome && <Button variant="ghost" data-window-home="" onClick={() => go(true)}>{t('focus-back')}</Button>}
      </div>
    </Callout>
    {question}
  </section></main>;
}

// A first draw that fails is thrown away, and with it the drafts the window had taken from the storage while it was drawn.
let start: DraftsAtStart | undefined;

interface Failure { error?: unknown; held?: HeldDrafts }

export class WindowNet extends Component<{ children: ReactNode }, Failure> {
  state: Failure = {};
  constructor(props: { children: ReactNode }) { super(props); start ??= draftsAtStart(); }
  static getDerivedStateFromError(error: unknown) {
    // React draws the window once more after this, and that may succeed: so what was typed is only read here, while its composers are still
    // there, and stored in `componentDidCatch`, when they are gone. Stored now, words sent later would come back after a reload.
    if (start) putBackDrafts(start);
    return { error, held: readHeldDrafts() };
  }
  componentDidCatch() {
    if (this.state.held) storeHeldDrafts(this.state.held);
    start = undefined;
  }
  componentDidMount() { if (this.state.error === undefined) start = undefined; }
  componentWillUnmount() { start = undefined; }
  render() { return 'error' in this.state ? <WindowLost updated={this.state.error instanceof PartMissing} /> : this.props.children; }
}
