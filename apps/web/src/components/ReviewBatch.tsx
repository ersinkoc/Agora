// t-10701: choose several reports in Review and accept them together (docs/ux/board.md "Accept several"). The decisions are the ones a
// card's own Accept sends, one per card, in turn (`reviewAccept.ts`); Return stays one card at a time.
import * as Dialog from '@radix-ui/react-dialog';
import { useCallback, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import { agora } from '../gen/agora.js';
import { t } from '../i18n';
import { visible } from '../net/hidden';
import type { BoardModel } from '../net/view';
import { BoardReview, BoardReviewContext, reviewMayDecide } from './BoardReview';
import { TITLE_MAX, plain } from './boardColumns';
import { acceptInTurn, choiceOf, type AcceptOutcome, type ReviewChoice } from './reviewAccept';
import { Icon } from './Icon';
import { Button } from './kit';

type Phase = 'confirm' | 'run' | 'result';

/** What a card in Review gets while the person chooses: whether it is chosen, and the toggle (`range`: Shift held, from the last one). */
export interface ReviewChoose { on: boolean; toggle: (range: boolean) => void }

export function useReviewBatch(board: BoardModel, shown: readonly string[]): {
  choosing: boolean;
  /** The Review column's own control: Choose several, or Cancel while choosing. */
  head: ReactNode;
  chooseFor: (id: string) => ReviewChoose | undefined;
  bar: ReactNode;
  dialog: ReactNode;
} {
  const api = useContext(BoardReviewContext);
  const writer = board.writer?.id;
  const mayDecide = reviewMayDecide(api, writer, board.frozen);
  const choosable = useMemo(() => board.tasks.flatMap(task => { const choice = choiceOf(task); return choice ? [choice] : []; }), [board.tasks]);
  const [choosing, setChoosing] = useState(false);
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
  const opener = useRef<HTMLButtonElement>(null);
  const end = useCallback(() => {
    gen.current++; stop.current = true;
    setChoosing(false); setChosen(new Map()); setPhase(undefined); setList([]); setOutcomes(new Map()); setHidden(false); last.current = undefined;
  }, []);
  useEffect(() => end, [board.projectId, writer, end]);
  // A board that can no longer take the decisions (frozen, the link down) leaves choosing; a run already going stops after its card.
  useEffect(() => { if (!mayDecide && phase !== 'run') end(); }, [mayDecide, phase, end]);
  // A chosen card that left Review by another hand is no longer chosen, unless a run is reporting on it.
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

  const run = async (choices: readonly ReviewChoice[]) => {
    if (!api) return;
    const mine = ++gen.current;
    stop.current = false;
    setPhase('run'); setOutcomes(new Map());
    const decision = agora.v1.TaskReviewDecision.TASK_REVIEW_DECISION_ACCEPT;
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
    // What was not accepted stays chosen, at the revision it was chosen at; everything accepted leaves the column by itself.
    const left = new Map([...chosen].filter(([id]) => outcomes.get(id) !== 'accepted'));
    setPhase(undefined); setList([]); setOutcomes(new Map());
    if (left.size === 0) { setChoosing(false); setChosen(new Map()); } else setChosen(left);
  };

  const head = !mayDecide || (!choosing && choosable.length < 2) ? null : choosing
    ? <Button ref={opener} size="sm" variant="ghost" data-review-batch="cancel" disabled={phase === 'run'} onClick={end}>{t('board-batch-cancel')}</Button>
    : <Button ref={opener} size="sm" data-review-batch="choose" onClick={() => setChoosing(true)}>{t('board-batch-choose')}</Button>;

  const accepted = [...outcomes.values()].filter(outcome => outcome === 'accepted').length;
  const bar = choosing && <div role="toolbar" aria-label={t('board-batch-bar')} data-review-batch-bar=""
    className="review-batch-bar">
    {phase === 'run' && hidden
      ? <span role="status" className="font-semibold tabular-nums">{t('board-batch-running', { done: outcomes.size, total: list.length })}</span>
      : <span className="font-semibold tabular-nums" aria-live="polite">{t('board-batch-chosen', { count: chosen.size })}</span>}
    {!phase && chosen.size < choosable.length && <Button size="sm" variant="ghost" data-review-batch="all"
      onClick={() => setChosen(new Map(choosable.map(choice => [choice.id, chosen.get(choice.id) ?? choice])))}>{t('board-batch-all', { count: choosable.length })}</Button>}
    {!phase && chosen.size > 0 && <Button size="sm" variant="ghost" data-review-batch="clear" onClick={() => { setChosen(new Map()); last.current = undefined; }}>{t('board-batch-clear')}</Button>}
    {phase === 'run' && hidden && <Button size="sm" onClick={() => setHidden(false)}>{t('board-batch-show')}</Button>}
    {!phase && <Button size="sm" variant="primary" data-review-batch="accept" disabled={chosen.size === 0}
      onClick={() => { setList(choosable.filter(choice => chosen.has(choice.id)).map(choice => chosen.get(choice.id) ?? choice)); setPhase('confirm'); }}>
      {t('board-batch-accept', { count: chosen.size })}</Button>}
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
  const rowTitle = (choice: ReviewChoice) => <span className="min-w-0 font-semibold wrap-anywhere" dir="auto" title={visible(choice.title)}>{plain(visible(choice.title).trim() || t('board-task-untitled'), TITLE_MAX)}</span>;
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
        <Dialog.Title className="kit-dialog__title">{phase === 'confirm' ? t('board-batch-confirm-title', { count: list.length })
          : phase === 'run' ? t('board-batch-running', { done: outcomes.size, total: list.length })
          : t('board-batch-result-title', { done: accepted, total: list.length })}</Dialog.Title>
        <Dialog.Description className="kit-dialog__body">{phase === 'confirm' ? t('board-batch-confirm-body')
          : phase === 'run' ? t('board-batch-running-body')
          : failed.length ? t('board-batch-result-body', { count: failed.length }) : t('board-batch-result-all')}</Dialog.Description>
        {phase === 'run' && <progress className="review-batch__progress" value={outcomes.size} max={list.length}
          aria-label={t('board-batch-running', { done: outcomes.size, total: list.length })} />}
        <ul className="review-batch__rows" data-review-batch-rows="">
          {(phase === 'result' ? failed : list).map(choice => {
            const outcome = outcomes.get(choice.id);
            return <li key={choice.id} className="review-batch__row" data-review-batch-row={choice.taskId} data-outcome={outcome}>
              <div className="flex min-w-0 items-start gap-2">
                {rowTitle(choice)}
                <span className="ms-auto shrink-0 text-caption text-muted" dir="auto">{plain(visible(choice.owner), 32)}</span>
                {phase === 'run' && <span className="shrink-0 text-caption">{outcome === 'accepted'
                  ? <span className="text-finished">{t('board-batch-row-accepted')}</span>
                  : outcome ? <span className="text-risk">{t('board-batch-row-not')}</span> : t('board-batch-row-next')}</span>}
              </div>
              {phase === 'result' && <span className={`text-caption ${outcome === 'failed' || outcome === 'refused' ? 'text-risk' : 'text-muted'}`}>{why(outcome)}</span>}
              {phase === 'confirm' && <BoardReview projectId={board.projectId} taskId={choice.taskId} writer={writer} frozen inline
                review={{ revision: Number(choice.revision), reportRevision: choice.revision, state: 'pending' }} />}
            </li>;
          })}
        </ul>
        {phase === 'confirm' && <ul className="review-batch__notes">
          <li>{t('board-batch-note-done', { count: list.length })}</li>
          <li>{t('board-batch-note-waits')}</li>
          <li>{t('board-batch-note-quiet')}</li>
        </ul>}
        <div className="kit-dialog__actions">
          {phase === 'confirm' && <>
            <Button onClick={() => { setPhase(undefined); setList([]); }}>{t('board-batch-keep')}</Button>
            <Button variant="primary" data-review-batch="go" onClick={() => void run(list)}>{t('board-batch-go', { count: list.length })}</Button>
          </>}
          {phase === 'run' && <Button data-review-batch="stop" onClick={() => { stop.current = true; }}>{t('board-batch-stop')}</Button>}
          {phase === 'result' && <Button variant="primary" data-review-batch="close" onClick={finish}>{t('board-batch-close')}</Button>}
        </div>
      </Dialog.Content>
    </Dialog.Portal>
  </Dialog.Root>;

  return {
    choosing,
    head,
    chooseFor: id => choosing && choosable.some(choice => choice.id === id) ? { on: chosen.has(id), toggle: range => toggle(id, range) } : undefined,
    bar,
    dialog,
  };
}
