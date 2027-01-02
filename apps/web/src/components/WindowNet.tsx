// The last net (t-19513): an error that nothing inside the window caught made React take the whole window away, without a word. It is drawn
// outside everything the window provides, so it needs only what is in by then: the words, the styles of the entry and the kit.
import { Component, type ReactNode } from 'react';
import { t } from '../i18n';
import { keepForReload, type DraftsAtStart, draftsAtStart } from '../net/reloadDrafts';
import { Button, Callout } from './kit';
import { PartMissing, useReload } from './UpdatedNotice';

/** Nothing reloads by itself: a window that fails again at once says so again, and waits for the person. */
function WindowLost({ updated }: { updated: boolean }) {
  const { reload, problem, question } = useReload();
  return <main className="signin" data-window-lost=""><section className="signin__card">
    <Callout icon={updated ? 'download' : 'warn'} title={t(updated ? 'app-updated' : 'window-lost')} alert>
      {!updated && <p className="m-0">{t('window-lost-hint')}</p>}{problem && <p role="status" className="m-0">{problem}</p>}
      <Button variant="primary" className="mt-2" onClick={reload}>{t('app-updated-reload')}</Button>
    </Callout>
    {question}
  </section></main>;
}

// A render that fails is not committed, so the drafts the window took from the storage while it was drawn would be gone with it.
let start: DraftsAtStart | undefined;

export class WindowNet extends Component<{ children: ReactNode }, { error?: unknown }> {
  state: { error?: unknown } = {};
  constructor(props: { children: ReactNode }) { super(props); start ??= draftsAtStart(); }
  static getDerivedStateFromError(error: unknown) {
    // Here the composers are still there; once this is drawn they are not, and what was typed in them went with them.
    keepForReload(start);
    start = undefined;
    return { error };
  }
  componentDidMount() { if (this.state.error === undefined) start = undefined; }
  componentWillUnmount() { start = undefined; }
  render() { return 'error' in this.state ? <WindowLost updated={this.state.error instanceof PartMissing} /> : this.props.children; }
}
