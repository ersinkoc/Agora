// ADR-0171 (t-5890 step 3): in the Start an agent dialog, a new folder inside the folder being browsed, and a repository cloned onto
// the chosen machine. The machine checks every field (the name, the address, the target) and answers with a stable code; the window
// only says it in words. A clone shows its progress lines while it runs, can be cancelled, and on success the dialog goes on with the
// new folder chosen.
import { useEffect, useRef, useState } from 'react';
import { t } from '../i18n';
import { errorText } from '../net/errorText';
import { isUntrustedRefusal } from '../net/approval';
import { CommandError } from '../net/live';
import { repoName, type CloneState, type FolderActions } from '../net/repoClone';
import { visible } from '../net/hidden';
import { Icon } from './Icon';
import { Button, Callout } from './kit';

type Failure = { code: string; params: Record<string, string> };

const failureOf = (e: unknown): Failure =>
  e instanceof CommandError ? { code: e.code, params: e.params } : { code: (e as { code?: string })?.code ?? 'error', params: {} };

/** The words for a failure: its code's message with its parameters, or `fallback` for a code this window has no words for. */
function failureText(f: Failure, fallback: string, guest = false): string {
  // t-19136 F2: a machine that does not trust this browser's signature says so as the start dialog does, never by the request's
  // inner name ("the answer to the directory request could not be verified").
  // Trusting a browser on a machine is the owner's step, so a person who is not the owner is sent to them.
  if (isUntrustedRefusal(f.code)) return t(guest ? 'approval-not-trusted-guest' : 'approval-not-trusted');
  return errorText(f.code, f.params) ?? t(fallback);
}

const ENTER = (e: React.KeyboardEvent) => e.key === 'Enter' && !e.nativeEvent.isComposing && e.keyCode !== 229;

/** The form "New folder…" opens in the folder browser: one name, made inside `parent`; `onMade` gets the machine's path of it. */
export function NewFolder({ node, parent, make, onMade, onClose }: {
  node: string; parent: string;
  make: NonNullable<FolderActions['makeFolder']>;
  onMade: (path: string) => void;
  onClose: () => void;
}) {
  const [name, setName] = useState('');
  const [working, setWorking] = useState(false);
  const [failed, setFailed] = useState<Failure | undefined>();
  const workingRef = useRef(false);
  const genRef = useRef(0);
  useEffect(() => {
    genRef.current++;
    workingRef.current = false;
    setWorking(false);
    setFailed(undefined);
    return () => {
      genRef.current++;
      workingRef.current = false;
    };
  }, [node, parent]);
  const submit = async () => {
    const trimmed = name.trim();
    if (!trimmed || workingRef.current) return;
    workingRef.current = true;
    const gen = ++genRef.current;
    setWorking(true);
    setFailed(undefined);
    try {
      const path = await make(node, parent, trimmed);
      if (genRef.current !== gen) return;
      onMade(path);
    } catch (e) {
      if (genRef.current !== gen) return;
      setFailed(failureOf(e));
    } finally {
      if (genRef.current === gen) {
        workingRef.current = false;
        setWorking(false);
      }
    }
  };
  return <div data-new-folder="" className="grid grid-cols-[minmax(0,1fr)] gap-1">
    <div className="flex items-center gap-1">
      <div className="start-path min-w-0 flex-1"><input value={name} autoFocus disabled={working} aria-label={t('start-new-folder-name')}
        placeholder={t('start-new-folder-name')} onChange={(e) => { setName(e.target.value); setFailed(undefined); }}
        onKeyDown={(e) => { if (ENTER(e)) void submit(); if (e.key === 'Escape') { e.stopPropagation(); onClose(); } }} />
      <Button variant="primary" size="sm" disabled={!name.trim() || working} onClick={() => void submit()}>{t('start-new-folder-make')}</Button></div>
      <button type="button" className="ide-iconbtn" disabled={working} onClick={onClose} aria-label={t('start-new-folder-cancel')} title={t('start-new-folder-cancel')}><Icon name="close" className="size-4" /></button>
    </div>
    {failed && <p role="alert" className="m-0 text-caption text-danger">{failureText(failed, 'start-new-folder-failed')}</p>}
  </div>;
}

/** What was typed for a clone, kept by the dialog while another tab is shown. */
export interface CloneDraft { address: string; name: string; branch: string; submodules: boolean }

/** "Clone a repository": the address, where (a parent folder and a name), a branch, submodules; then its progress, until it ends. */
export function CloneRepo({ node, parent: initialParent, actions, draft, onCloned, onRunning, guest }: {
  node: string; parent: string;
  /** t-19136 F2: not the owner's window (see StartAgent's `guest`). */
  guest?: boolean;
  actions: Required<Pick<FolderActions, 'clone' | 'board'>> & Pick<FolderActions, 'cancelClone'>;
  /** Read when the form opens, written as it is filled in. */
  draft: CloneDraft;
  onCloned: (path: string) => void;
  /** Whether a clone runs: the dialog stays on it until it ends. */
  onRunning: (running: boolean) => void;
}) {
  // t-6143: a clone still running on this machine (also one from before a reload) is shown as it was asked, with its Stop.
  const [runningNow] = useState(() => actions.board.running(node));
  const [address, setAddress] = useState(runningNow?.ask?.address ?? draft.address);
  const [parent, setParent] = useState(runningNow?.ask?.parent || initialParent);
  const [name, setName] = useState(runningNow?.ask?.name ?? draft.name);
  const [branch, setBranch] = useState(runningNow?.ask?.branch ?? draft.branch);
  const [submodules, setSubmodules] = useState(runningNow?.ask?.submodules ?? draft.submodules);
  const [starting, setStarting] = useState(false);
  const [failed, setFailed] = useState<Failure | undefined>();
  const [state, setState] = useState<CloneState | undefined>(runningNow);
  const [cancelling, setCancelling] = useState(false);
  const told = useRef(false);
  const startingRef = useRef(false);
  const cancellingRef = useRef(false);
  const cloneGen = useRef(0);
  useEffect(() => {
    cloneGen.current++;
    startingRef.current = false;
    cancellingRef.current = false;
    setStarting(false);
    setCancelling(false);
    return () => {
      cloneGen.current++;
      startingRef.current = false;
      cancellingRef.current = false;
    };
  }, [node]);
  useEffect(() => {
    if (!state) return;
    return actions.board.watch(node, state.cloneId, (s) => setState(s));
  }, [actions.board, node, state?.cloneId]);
  useEffect(() => {
    if (state?.done && !state.error && !told.current) { told.current = true; onCloned(state.path); }
  }, [state, onCloned]);
  const running = !!state && !state.done;
  useEffect(() => { Object.assign(draft, { address, name, branch, submodules }); }, [draft, address, name, branch, submodules]);
  useEffect(() => { onRunning(running); return () => onRunning(false); }, [running, onRunning]);
  const hint = repoName(address);
  const start = async () => {
    if (!address.trim() || !parent.trim() || startingRef.current || running) return;
    startingRef.current = true;
    const gen = ++cloneGen.current;
    setStarting(true);
    setFailed(undefined);
    told.current = false;
    try {
      const { cloneId, path } = await actions.clone(node, { address: address.trim(), parent: parent.trim(), name: name.trim(), branch: branch.trim(), submodules });
      if (cloneGen.current !== gen) return;
      setState(actions.board.get(node, cloneId) ?? actions.board.started(node, cloneId, path));
    } catch (e) {
      if (cloneGen.current === gen) setFailed(failureOf(e));
    } finally {
      if (cloneGen.current === gen) {
        startingRef.current = false;
        setStarting(false);
      }
    }
  };
  const cancel = async () => {
    if (!state || !actions.cancelClone || cancellingRef.current) return;
    cancellingRef.current = true;
    const gen = cloneGen.current;
    setCancelling(true);
    try {
      await actions.cancelClone(node, state.cloneId);
    } catch (e) {
      // A clone brought back after a reload may have ended unseen: the hub no longer follows it, so it is forgotten here too.
      // Otherwise the clone's end says what happened.
      if (cloneGen.current === gen && state.restored && failureOf(e).code === 'auth.forbidden') {
        actions.board.forget(node, state.cloneId);
        setState(undefined);
      }
    } finally {
      if (cloneGen.current === gen) {
        cancellingRef.current = false;
        setCancelling(false);
      }
    }
  };
  const ended = state?.done && state.error ? state.error : undefined;
  const locked = starting || running;
  // A changed field is a new request: the last refusal or failed clone no longer applies to it.
  const edited = () => { setFailed(undefined); if (state?.done) setState(undefined); };
  return <div data-clone-repo="" className="grid gap-2">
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
    {failed && <p role="alert" className="m-0 text-caption text-danger">{failureText(failed, 'start-clone-failed', guest)}</p>}
    {/* A failure keeps its way on in view: "Try again" is in the box that says what went wrong, under its words in this narrow column
        (a container: the Callout puts its actions below the text when it is narrow). */}
    {ended && <div data-clone-failed="" className="@container">
      <Callout tone="danger" icon="warn" alert title={t('start-clone-failed')}
        actions={<Button variant="primary" size="sm" disabled={!address.trim() || !parent.trim() || starting} onClick={() => void start()}><Icon name="download" className="size-4" />{t('start-clone-again')}</Button>}>
        <span className="text-caption">{failureText(ended, 'start-clone-failed', guest)}</span>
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
