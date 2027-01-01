// t-10701: choose several reports in Review and accept them together (docs/ux/task-board.md "Accept several"). The decisions are the ones a
// card's own Accept sends, one per card, in turn (`reviewAccept.ts`). t-11729 (the maintainer, 2026-12-20): each report the person may
// decide on has its box, the column's head selects all the filter shows, and the selected ones are returned together too, each as a
// card's own Return to Backlog.
import { AnswerButton } from './AnswerButton';
import * as Dialog from '@radix-ui/react-dialog';
import { useCallback, useContext, useEffect, useMemo, useRef, useState, type KeyboardEvent, type ReactNode } from 'react';
import { agora } from '../gen/agora.js';
import { t } from '../i18n';
import { visible } from '../net/hidden';
import { visibleText } from '../net/untrustedText';
import type { BoardModel } from '../net/view';
import { BoardReview, BoardReviewContext, reviewMayDecide } from './BoardReview';
import { TITLE_MAX, plain, plainProse } from './boardColumns';
import { acceptInTurn, choiceOf, type AcceptOutcome, type ReviewChoice } from './reviewAccept';
import { Icon } from './Icon';
import { Button } from './kit';
import { flowKey } from '../flows/flowSource';

type Phase = 'confirm' | 'run' | 'result';
/** What the run sends for each selected report. */
type Kind = 'accept' | 'return';

/** The dialog's words for each kind: Return has its own, and no note on tasks that build on them (a return never waits). */
const WORDS = {
  accept: { title: 'board-batch-confirm-title', body: 'board-batch-confirm-body', done: 'board-batch-note-done', go: 'board-batch-go', running: 'board-batch-running',
    runningBody: 'board-batch-running-body', rowDone: 'board-batch-row-accepted', rowNot: 'board-batch-row-not', result: 'board-batch-result-title',
    resultBody: 'board-batch-result-body', resultAll: 'board-batch-result-all' },
  return: { title: 'board-batch-return-confirm-title', body: 'board-batch-return-confirm-body', done: 'board-batch-return-note-done', go: 'board-batch-return-go',
    running: 'board-batch-return-running', runningBody: 'board-batch-return-running-body', rowDone: 'board-batch-return-row-done', rowNot: 'board-batch-return-row-not',
    result: 'board-batch-return-result-title', resultBody: 'board-batch-return-result-body', resultAll: 'board-batch-return-result-all' },
} as const;

/** What a report in Review gets where the person may decide on it: whether it is selected, and the toggle (`range`: Shift held, from the
 *  last one). */
export interface ReviewChoose { on: boolean; toggle: (range: boolean) => void }

/** `shown`: the Review column's cards as the board shows them now (its filter and its page), in order. Only those are selected. */
export function useReviewBatch(board: BoardModel, shown: readonly string[]): {
  /** The Review column's own control: the box that selects every report shown (checked, mixed or empty). */
  head: ReactNode;
  chooseFor: (id: string) => ReviewChoose | undefined;
  /** Ctrl+A (Cmd+A) inside the Review column selects every report shown. */
  onKeyDown: (event: KeyboardEvent<HTMLElement>) => void;
  bar: ReactNode;
  dialog: ReactNode;
} {
  const api = useContext(BoardReviewContext);
  const writer = board.writer?.id;
  const mayDecide = reviewMayDecide(api, writer, board.frozen);
  const choosable = useMemo(() => {
    const byId = new Map(board.tasks.map(task => [task.id, task]));
    return shown.flatMap(id => { const task = byId.get(id); const choice = task && choiceOf(task); return choice ? [choice] : []; });
  }, [board.tasks, shown]);
  const on = mayDecide && choosable.length > 0;
  const [kind, setKind] = useState<Kind>('accept');
  const [chosen, setChosen] = useState<ReadonlyMap<string, ReviewChoice>>(new Map());
  const [phase, setPhase] = useState<Phase>();
  const [list, setList] = useState<readonly ReviewChoice[]>([]);
  const [outcomes, setOutcomes] = useState<ReadonlyMap<string, AcceptOutcome>>(new Map());
  const [hidden, setHidden] = useState(false);
  const last = useRef<string>(undefined);
  const tasks = useRef(board.tasks);
  tasks.current = board.tasks;
  const gen = useRef(0);
  const stop = useRef(false);
  // One run at a time: two presses on Go before the dialog draws Stop would send a card's decision twice (agent-249, G1).
  const running = useRef(false);
  const opener = useRef<HTMLInputElement>(null);
  const end = useCallback(() => {
    gen.current++; stop.current = true;
    setChosen(new Map()); setPhase(undefined); setList([]); setOutcomes(new Map()); setHidden(false); last.current = undefined;
  }, []);
  useEffect(() => end, [board.projectId, writer, end]);
  // A board that can no longer take the decisions (frozen, the link down) leaves choosing; a run already going stops after its card.
  useEffect(() => { if (!mayDecide && phase !== 'run') end(); }, [mayDecide, phase, end]);
  // A chosen card that left Review by another hand, or that the filter now hides, is no longer chosen, unless a run is reporting on it:
  // Accept and Return never take a report the person cannot see.
  useEffect(() => {
    if (phase) return;
    setChosen(current => {
      const live = new Set(choosable.map(choice => choice.id));
      const kept = [...current].filter(([id]) => live.has(id));
      return kept.length === current.size ? current : new Map(kept);
    });
  }, [choosable, phase]);

  const toggle = (id: string, range: boolean) => {
    const choice = choosable.find(item => item.id === id);
    if (!choice || phase) return;
    // The anchor is read now: the state update below runs later, after `last` names this card.
    const anchor = range ? last.current : undefined;
    setChosen(current => {
      const next = new Map(current);
      const on = !current.has(id);
      const from = anchor ? shown.indexOf(anchor) : -1;
      const to = shown.indexOf(id);
      const ids = from >= 0 && to >= 0 ? shown.slice(Math.min(from, to), Math.max(from, to) + 1) : [id];
      for (const each of ids) {
        const item = choosable.find(c => c.id === each);
        if (!item) continue;
        // The revision is the one seen now: a newer report later is never accepted unread.
        if (on) next.set(each, next.get(each) ?? item); else next.delete(each);
      }
      return next;
    });
    last.current = id;
  };

  const all = choosable.length > 0 && choosable.every(choice => chosen.has(choice.id));
  const selectAll = () => {
    if (phase) return;
    // The revision is the one seen now, as a card's own box takes it.
    setChosen(new Map(choosable.map(choice => [choice.id, chosen.get(choice.id) ?? choice])));
  };
  const clear = () => { setChosen(new Map()); last.current = undefined; };
  const onKeyDown = (event: KeyboardEvent<HTMLElement>) => {
    if (!on || phase || event.key.toLowerCase() !== 'a' || !(event.ctrlKey || event.metaKey) || event.altKey || event.shiftKey) return;
    if (event.target instanceof Element && event.target.closest('input:not([type=checkbox]), textarea, [contenteditable=""], [contenteditable="true"]')) return;
    event.preventDefault();
    selectAll();
  };
  useEffect(() => {
    const box = opener.current;
    if (box) box.indeterminate = chosen.size > 0 && !all;
  });

  const run = async (choices: readonly ReviewChoice[], what: Kind) => {
    if (!api || running.current) return;
    running.current = true;
    try { await runOnce(choices, what); } finally { running.current = false; }
  };
  const runOnce = async (choices: readonly ReviewChoice[], what: Kind) => {
    if (!api) return;
    const mine = ++gen.current;
    stop.current = false;
    setPhase('run'); setOutcomes(new Map());
    const decision = what === 'return' ? agora.v1.TaskReviewDecision.TASK_REVIEW_DECISION_RETURN : agora.v1.TaskReviewDecision.TASK_REVIEW_DECISION_ACCEPT;
    await acceptInTurn(choices, {
      send: choice => {
        const request = { projectId: board.projectId, taskId: choice.taskId, reportRevision: choice.revision, decision };
        if (writer) return api.decideLocal ? api.decideLocal(writer, request) : Promise.reject(new Error('board.frozen'));
        return api.decide ? api.decide(request) : Promise.reject(new Error('board.frozen'));
      },
      tasks: () => tasks.current,
      stopped: () => stop.current || gen.current !== mine,
      step: (id, outcome) => { if (gen.current === mine) setOutcomes(current => new Map(current).set(id, outcome)); },
    });
    if (gen.current !== mine) return;
    setPhase('result'); setHidden(false);
  };

  const finish = () => {
    // What was not decided stays chosen, at the revision it was chosen at; everything decided leaves the column by itself. The outcome
    // `accepted` is `acceptInTurn`'s word for "decided" for both kinds: for Return it means returned.
    const left = new Map([...chosen].filter(([id]) => outcomes.get(id) !== 'accepted'));
    setPhase(undefined); setList([]); setOutcomes(new Map());
    setChosen(left);
  };
  const confirm = (what: Kind) => {
    setKind(what);
    setList(choosable.filter(choice => chosen.has(choice.id)).map(choice => chosen.get(choice.id) ?? choice));
    setPhase('confirm');
  };

  const head = on && <label className="review-batch-all" title={t('board-batch-all', { count: choosable.length })}>
    <input ref={opener} type="checkbox" className="review-choose" data-review-batch="all" checked={all} disabled={!!phase}
      aria-label={t('board-batch-all', { count: choosable.length })} onChange={() => (all ? clear() : selectAll())} />
    <span aria-hidden>{t('board-batch-all-short')}</span>
  </label>;

  const words = WORDS[kind];
  const accepted = [...outcomes.values()].filter(outcome => outcome === 'accepted').length;
  const bar = (chosen.size > 0 || phase) && <div role="toolbar" aria-label={t('board-batch-bar')} data-review-batch-bar=""
    className="review-batch-bar">
    {phase === 'run' && hidden
      ? <span role="status" className="font-semibold tabular-nums">{t(words.running, { done: outcomes.size, total: list.length })}</span>
      : <span className="font-semibold tabular-nums" aria-live="polite">{t('board-batch-chosen', { count: chosen.size })}</span>}
    {phase === 'run' && hidden && <Button size="sm" onClick={() => setHidden(false)}>{t('board-batch-show')}</Button>}
    {!phase && <Button size="sm" variant="primary" data-review-batch="accept" disabled={chosen.size === 0} onClick={() => confirm('accept')}>
      {t('board-batch-accept', { count: chosen.size })}</Button>}
    {!phase && <Button size="sm" data-review-batch="return" disabled={chosen.size === 0} onClick={() => confirm('return')}>
      {t('board-batch-return', { count: chosen.size })}</Button>}
    {!phase && chosen.size > 0 && <Button size="sm" variant="ghost" data-review-batch="clear" onClick={() => { clear(); opener.current?.focus(); }}>{t('board-batch-clear')}</Button>}
  </div>;

  // t-10983: each step's own button replaces the one pressed (Accept → Stop → Close), so a keyboard's focus would rest on the dialog
  // itself; it moves to the step's button instead, unless the person has put it somewhere in the dialog already.
  const content = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const box = content.current;
    const step = phase === 'run' ? 'stop' : phase === 'result' ? 'close' : undefined;
    if (!box || !step || (document.activeElement !== box && box.contains(document.activeElement))) return;
    box.querySelector<HTMLElement>(`[data-review-batch="${step}"]`)?.focus();
  }, [phase, hidden]);
  const why = (outcome: AcceptOutcome | undefined) => t(`board-batch-why-${outcome ?? 'unsent'}`);
  const failed = list.filter(choice => outcomes.get(choice.id) !== 'accepted');
  const rowTitle = (choice: ReviewChoice) => <span className="min-w-0 font-semibold wrap-anywhere" dir="auto" title={visibleText(choice.title)}>{plainProse(visibleText(choice.title).trim() || t('board-task-untitled'), TITLE_MAX)}</span>;
  const dialog = phase && !(phase === 'run' && hidden) && <Dialog.Root open onOpenChange={open => {
    if (open) return;
    if (phase === 'confirm') { setPhase(undefined); setList([]); }
    else if (phase === 'run') setHidden(true);
    else finish();
  }}>
    <Dialog.Portal>
      <Dialog.Overlay className="kit-overlay" />
      <Dialog.Content ref={content} className="kit-dialog review-batch" data-review-batch-dialog={phase} aria-busy={phase === 'run' || undefined}
        onCloseAutoFocus={event => { event.preventDefault(); opener.current?.focus(); }}>
        <span aria-hidden className={`kit-chip ${phase === 'result' && failed.length ? 'kit-tone-plain' : 'kit-tone-finished'}`}><Icon name={phase === 'result' && failed.length ? 'warn' : 'check'} /></span>
        <Dialog.Title className="kit-dialog__title">{phase === 'confirm' ? t(words.title, { count: list.length })
          : phase === 'run' ? t(words.running, { done: outcomes.size, total: list.length })
          : t(words.result, { done: accepted, total: list.length })}</Dialog.Title>
        <Dialog.Description className="kit-dialog__body">{phase === 'confirm' ? t(words.body)
          : phase === 'run' ? t(words.runningBody)
          : failed.length ? t(words.resultBody, { count: failed.length }) : t(words.resultAll)}</Dialog.Description>
        {phase === 'run' && <progress className="review-batch__progress" value={outcomes.size} max={list.length}
          aria-label={t(words.running, { done: outcomes.size, total: list.length })} />}
        <ul className="review-batch__rows" data-review-batch-rows="">
          {(phase === 'result' ? failed : list).map(choice => {
            const outcome = outcomes.get(choice.id);
            return <li key={choice.id} className="review-batch__row" data-review-batch-row={choice.taskId} data-outcome={outcome}>
              <div className="flex min-w-0 items-start gap-2">
                {rowTitle(choice)}
                <span className="ms-auto shrink-0 text-caption text-muted" dir="auto">{plain(visible(choice.owner), 32)}</span>
                {phase === 'run' && <span className="shrink-0 text-caption">{outcome === 'accepted'
                  ? <span className="text-finished">{t(words.rowDone)}</span>
                  : outcome ? <span className="text-risk">{t(words.rowNot)}</span> : t('board-batch-row-next')}</span>}
              </div>
              {phase === 'result' && <span className={`text-caption ${outcome === 'failed' || outcome === 'refused' ? 'text-risk' : 'text-muted'}`}>{why(outcome)}</span>}
              {phase === 'confirm' && <BoardReview projectId={board.projectId} taskId={choice.taskId} writer={writer} frozen inline flowKey={flowKey(board)} flowRun={board.tasks.find((task) => task.id === choice.id)?.flowRun}
                review={{ revision: Number(choice.revision), reportRevision: choice.revision, state: 'pending' }} />}
            </li>;
          })}
        </ul>
        {phase === 'confirm' && <ul className="review-batch__notes">
          <li>{t(words.done, { count: list.length })}</li>
          {kind === 'accept' && <li>{t('board-batch-note-waits')}</li>}
          <li>{t('board-batch-note-quiet')}</li>
        </ul>}
        <div className="kit-dialog__actions">
          {phase === 'confirm' && <>
            <Button onClick={() => { setPhase(undefined); setList([]); }}>{t('board-batch-keep')}</Button>
            <AnswerButton variant="primary" data-review-batch="go" data-review-batch-kind={kind} onClick={() => void run(list, kind)}>{t(words.go, { count: list.length })}</AnswerButton>
          </>}
          {phase === 'run' && <Button data-review-batch="stop" onClick={() => { stop.current = true; }}>{t('board-batch-stop')}</Button>}
          {phase === 'result' && <Button variant="primary" data-review-batch="close" onClick={finish}>{t('board-batch-close')}</Button>}
        </div>
      </Dialog.Content>
    </Dialog.Portal>
  </Dialog.Root>;

  return {
    head,
    chooseFor: id => on && choosable.some(choice => choice.id === id) ? { on: chosen.has(id), toggle: range => toggle(id, range) } : undefined,
    onKeyDown,
    bar,
    dialog,
  };
}
