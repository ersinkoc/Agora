// ADR-0171 (t-5890 step 3): in the Start an agent dialog, a new folder inside the folder being browsed, and a repository cloned onto
// the chosen machine. The machine checks every field (the name, the address, the target) and answers with a stable code; the window
// only says it in words. A clone shows its progress lines while it runs, can be cancelled, and on success the dialog goes on with the
// new folder chosen.
import { useEffect, useRef, useState } from 'react';
import { t } from '../i18n';
import { errorText } from '../net/errorText';
import { CommandError } from '../net/live';
import { repoName, type CloneState, type FolderActions } from '../net/repoClone';
import { visible } from '../net/hidden';
import { Icon } from './Icon';
import { Button, Callout } from './kit';

type Failure = { code: string; params: Record<string, string> };

const failureOf = (e: unknown): Failure =>
  e instanceof CommandError ? { code: e.code, params: e.params } : { code: (e as { code?: string })?.code ?? 'error', params: {} };

/** The words for a failure: its code's message with its parameters, or `fallback` for a code this window has no words for. */
function failureText(f: Failure, fallback: string): string {
  return errorText(f.code, f.params) ?? t(fallback);
}

const ENTER = (e: React.KeyboardEvent) => e.key === 'Enter' && !e.nativeEvent.isComposing && e.keyCode !== 229;

/** "New folder…" in the folder browser: one name, made inside `parent`; `onMade` gets the machine's path of it. */
export function NewFolder({ node, parent, busy, make, onMade }: {
  node: string; parent: string; busy: boolean;
  make: NonNullable<FolderActions['makeFolder']>;
  onMade: (path: string) => void;
}) {
  const [open, setOpen] = useState(false);
  const [name, setName] = useState('');
  const [working, setWorking] = useState(false);
  const [failed, setFailed] = useState<Failure | undefined>();
  useEffect(() => { setOpen(false); setName(''); setFailed(undefined); }, [node, parent]);
  const submit = async () => {
    if (!name.trim() || working) return;
    setWorking(true);
    setFailed(undefined);
    try {
      const path = await make(node, parent, name.trim());
      setOpen(false);
      setName('');
      onMade(path);
    } catch (e) {
      setFailed(failureOf(e));
    } finally {
      setWorking(false);
    }
  };
  if (!open) {
    return <Button variant="ghost" size="sm" className="justify-self-start" disabled={busy || !parent} onClick={() => setOpen(true)}>
      <Icon name="plus" className="size-4" />{t('start-new-folder')}
    </Button>;
  }
  return <div data-new-folder="" className="grid gap-1">
    <div className="flex items-center gap-1.5">
      <input value={name} autoFocus disabled={working} className="min-w-0 flex-1 text-body" aria-label={t('start-new-folder-name')}
        placeholder={t('start-new-folder-name')} onChange={(e) => { setName(e.target.value); setFailed(undefined); }}
        onKeyDown={(e) => { if (ENTER(e)) void submit(); if (e.key === 'Escape') { e.stopPropagation(); setOpen(false); } }} />
      <Button variant="primary" size="sm" disabled={!name.trim() || working} onClick={() => void submit()}>{t('start-new-folder-make')}</Button>
      <button type="button" className="ide-iconbtn" disabled={working} onClick={() => setOpen(false)} aria-label={t('start-new-folder-cancel')} title={t('start-new-folder-cancel')}><Icon name="close" className="size-4" /></button>
    </div>
    {failed && <p role="alert" className="m-0 text-caption text-danger">{failureText(failed, 'start-new-folder-failed')}</p>}
  </div>;
}

/** "Clone a repository": the address, where (a parent folder and a name), a branch, submodules; then its progress, until it ends. */
export function CloneRepo({ node, parent: initialParent, actions, onCloned, onClose }: {
  node: string; parent: string;
  actions: Required<Pick<FolderActions, 'clone' | 'board'>> & Pick<FolderActions, 'cancelClone'>;
  onCloned: (path: string) => void;
  onClose: () => void;
}) {
  // t-6137: a clone still running on this machine (also one from before a reload) is shown as it was asked, with its Stop.
  const [runningNow] = useState(() => actions.board.running(node));
  const [address, setAddress] = useState(runningNow?.ask?.address ?? '');
  const [parent, setParent] = useState(runningNow?.ask?.parent || initialParent);
  const [name, setName] = useState(runningNow?.ask?.name ?? '');
  const [branch, setBranch] = useState(runningNow?.ask?.branch ?? '');
  const [submodules, setSubmodules] = useState(runningNow?.ask?.submodules ?? false);
  const [starting, setStarting] = useState(false);
  const [failed, setFailed] = useState<Failure | undefined>();
  const [state, setState] = useState<CloneState | undefined>(runningNow);
  const [cancelling, setCancelling] = useState(false);
  const told = useRef(false);
  useEffect(() => {
    if (!state) return;
    return actions.board.watch(node, state.cloneId, (s) => setState(s));
  }, [actions.board, node, state?.cloneId]);
  useEffect(() => {
    if (state?.done && !state.error && !told.current) { told.current = true; onCloned(state.path); }
  }, [state, onCloned]);
  const running = !!state && !state.done;
  const hint = repoName(address);
  const start = async () => {
    if (!address.trim() || !parent.trim() || starting || running) return;
    setStarting(true);
    setFailed(undefined);
    told.current = false;
    try {
      const { cloneId, path } = await actions.clone(node, { address: address.trim(), parent: parent.trim(), name: name.trim(), branch: branch.trim(), submodules });
      setState(actions.board.get(node, cloneId) ?? actions.board.started(node, cloneId, path));
    } catch (e) {
      setFailed(failureOf(e));
    } finally {
      setStarting(false);
    }
  };
  const cancel = async () => {
    if (!state || !actions.cancelClone) return;
    setCancelling(true);
    try {
      await actions.cancelClone(node, state.cloneId);
    } catch (e) {
      // A clone brought back after a reload may have ended unseen: the hub no longer follows it, so it is forgotten here too.
      // Otherwise the clone's end says what happened.
      if (state.restored && failureOf(e).code === 'auth.forbidden') { actions.board.forget(node, state.cloneId); setState(undefined); }
    } finally { setCancelling(false); }
  };
  const ended = state?.done && state.error ? state.error : undefined;
  const locked = starting || running;
  // A changed field is a new request: the last refusal or failed clone no longer applies to it.
  const edited = () => { setFailed(undefined); if (state?.done) setState(undefined); };
  return <div data-clone-repo="" className="grid gap-2 rounded-m border border-line bg-surface-1 p-2">
    <div className="flex items-center gap-1.5">
      <Icon name="download" className="size-4 text-muted" />
      <h3 className="m-0 flex-1 text-body font-medium text-ink">{t('start-clone-title')}</h3>
      <button type="button" className="ide-iconbtn" disabled={running} onClick={onClose} aria-label={t('start-clone-close')} title={t('start-clone-close')}><Icon name="close" className="size-4" /></button>
    </div>
    {/* While a clone runs its fields are fixed and dimmed: what runs is what was asked. */}
    <fieldset disabled={locked} className={`m-0 grid min-w-0 gap-2 border-0 p-0 ${running ? 'opacity-60' : ''}`}>
    <label className="grid gap-1 text-caption text-muted">{t('start-clone-address')}
      <input value={address} autoFocus disabled={locked} dir="ltr" className="min-w-0 font-mono text-body" placeholder={t('start-clone-address-placeholder')}
        onChange={(e) => { setAddress(e.target.value); edited(); }} onKeyDown={(e) => { if (ENTER(e)) void start(); }} />
    </label>
    <label className="grid gap-1 text-caption text-muted">{t('start-clone-parent')}
      <input value={parent} disabled={locked} dir="ltr" className="min-w-0 font-mono text-body" onChange={(e) => { setParent(e.target.value); edited(); }} />
    </label>
    <div className="grid gap-2 min-[30rem]:grid-cols-2">
      <label className="grid gap-1 text-caption text-muted">{t('start-clone-name')}
        <input value={name} disabled={locked} className="min-w-0 text-body" placeholder={hint ? visible(hint) : ''} onChange={(e) => { setName(e.target.value); edited(); }} />
      </label>
      <label className="grid gap-1 text-caption text-muted">{t('start-clone-branch')}
        <input value={branch} disabled={locked} dir="ltr" className="min-w-0 font-mono text-body" placeholder={t('start-clone-branch-default')} onChange={(e) => { setBranch(e.target.value); edited(); }} />
      </label>
    </div>
    <label className="touch-row flex items-center gap-2 text-body"><input type="checkbox" checked={submodules} disabled={locked} onChange={(e) => setSubmodules(e.target.checked)} />{t('start-clone-submodules')}</label>
    </fieldset>
    {!ended && <p className="m-0 text-caption text-muted">{t('start-clone-credentials')}</p>}
    {running && <div data-clone-progress="" className="grid gap-1" aria-live="polite">
      <div className="h-1.5 overflow-hidden rounded-full bg-surface-2" role="progressbar" aria-label={t('start-clone-progress')} aria-valuemin={0} aria-valuemax={100} aria-valuenow={state.percent}>
        <div className="h-full bg-accent transition-[width]" style={{ width: `${state.percent}%` }} />
      </div>
      <code dir="ltr" className="block truncate text-caption text-muted" title={visible(state.line)}>{state.line ? visible(state.line) : t('start-clone-waiting')}</code>
    </div>}
    {failed && <p role="alert" className="m-0 text-caption text-danger">{failureText(failed, 'start-clone-failed')}</p>}
    {/* A failure keeps its way on in view: "Try again" is in the box that says what went wrong, under its words in this narrow column
        (a container: the Callout puts its actions below the text when it is narrow). */}
    {ended && <div data-clone-failed="" className="@container">
      <Callout tone="danger" icon="warn" alert title={t('start-clone-failed')}
        actions={<Button variant="primary" size="sm" disabled={!address.trim() || !parent.trim() || starting} onClick={() => void start()}><Icon name="download" className="size-4" />{t('start-clone-again')}</Button>}>
        <span className="text-caption">{failureText(ended, 'start-clone-failed')}</span>
      </Callout>
    </div>}
    {!ended && <div className="flex flex-wrap items-center justify-end gap-2">
      {running && actions.cancelClone && <Button size="sm" disabled={cancelling} onClick={() => void cancel()}>{t('start-clone-cancel')}</Button>}
      {!running && <Button variant="primary" size="sm" disabled={!address.trim() || !parent.trim() || starting} onClick={() => void start()}>
        <Icon name="download" className="size-4" />{t('start-clone-start')}
      </Button>}
    </div>}
  </div>;
}
