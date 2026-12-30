import { useRef } from 'react';
import { actsFreelyNow } from '../net/give';
import { t } from '../i18n';
import type { AgentTileModel } from '../model';
import { plain } from './boardColumns';
import { Icon } from './Icon';
import { useTip } from './Tip';

type WarningAgent = Pick<AgentTileModel, 'skipsPermissions' | 'resumePermissionReason' | 'session' | 'closed'>;

// t-12815: the tile's accessible name and every copy of the sign follow the same live mode and settings.
// A stopped agent can still have an old session in its last snapshot. Only its launch warning survives.
export const showsNoAsk = (a: WarningAgent) => a.closed ? !!a.skipsPermissions : actsFreelyNow(a);

// ADR-0059: the agent was started with an option that lets it act without asking. Shown wherever the agent is (the tree, its tile, its tab,
// its pane header, the board, the give-task picker) for its whole life (threat model T15).
// It is one sign and no words: a lightning bolt in the "risk" colour (the fixed red of `--diff-removed`), so it can never be read as the
// quota chip (an amber warning sign with its percentage) or as "needs you" (amber). The whole meaning ("Runs without asking: Started so
// that it acts without asking you first") is its accessible name and its tooltip. The tooltip opens on hover, on keyboard focus and on a
// tap; it is drawn over the page (a portal), so a row that clips its content or the window's edge never cuts it, it stays open while the
// pointer is on it, and Esc closes it.
// `nested`: it sits inside a button or a tab, which must stay the one stop, so it is not focusable there; the tooltip then opens when that
// control has keyboard focus, a tap on the sign shows it without pressing the control, and the meaning is part of the control's name
// (a control with its own aria-label must say it there: AgentTile).
// `bare`: in a dense row or a tab, the bolt alone in red, with no chip around it (redesign PR 7); the same name, tooltip and behaviour.
// `cause`: the agent's own name for the mode or setting that makes it act so, when the window knows it (a session switch); agent text, so
// it is shown as one plain short line.
// `look="tag"`: the chat composer's sign beside Mode, a red-tinted square as tall as the menus next to it (app.css `.no-ask--tag`); the
// same sign, name, tooltip and behaviour, only drawn on the danger tint.
export function NoAskBadge({ agent, words, nested, bare, session, approved, cause, look = 'chip' }: { agent: WarningAgent; words?: boolean; nested?: boolean; bare?: boolean; session?: boolean; approved?: boolean; cause?: string; look?: 'chip' | 'tag' }) {
  if (!showsNoAsk(agent)) {
    const reason = agent.resumePermissionReason;
    if (!reason) return null;
    const key = {
      policy_forbids: 'agent-resume-permission-policy',
      restore_disabled: 'agent-resume-permission-off',
      option_unavailable: 'agent-resume-permission-unavailable',
    } as const;
    return <Badge words={words} full={t(key[reason])} nested={!!nested} bare={!!bare} look="chip" kind="resume-asking" />;
  }
  // `session` (ADR-0090 Amendment A): it runs so after a switch and holds until it ends or is switched back. "With your approval" is said only when
  // this window saw that exact value approved (`approved`); after a restart, a resume or the agent's own switch it says only what is so.
  const switched = session ?? !agent.skipsPermissions;
  const why = t(switched ? (approved ? 'agent-does-not-ask-session-explain' : 'agent-does-not-ask-session-neutral-explain') : 'agent-does-not-ask-explain');
  const shown = cause ? plain(cause, 64) : '';
  const full = `${t('agent-does-not-ask')}: ${why}${shown ? `. ${t('agent-does-not-ask-cause', { value: shown })}` : ''}`;
  return <Badge words={words} full={full} nested={!!nested} bare={!!bare} look={look} kind={switched ? (approved ? 'session-approved' : 'session') : 'started'} />;
}

function Badge({ words, full, nested, bare, kind, look }: { words?: boolean; full: string; nested: boolean; bare: boolean; kind: string; look: 'chip' | 'tag' }) {
  const asking = kind === 'resume-asking';
  const ref = useRef<HTMLSpanElement>(null);
  // The kit's tooltip (Tip.tsx), first written for this sign; its bubble keeps `data-no-ask-tip` for the checks that look for it.
  const tip = useTip(ref, full, nested, { 'data-no-ask-tip': '' });
  return (
    <span ref={ref} role="img" aria-label={full} data-no-ask={kind} data-look={look} className={look === 'tag' ? 'no-ask--tag' : `${bare ? 'inline-flex items-center' : 'ide-chip px-1'} w-fit flex-none self-center justify-self-start ${asking ? 'text-muted' : 'border-risk/60 text-risk'}`}
      {...tip.hover} {...tip.own}>
      <Icon name={asking ? 'lock' : 'bolt'} className="size-3.5" />
      {words && <span>{asking ? full : t('agent-does-not-ask')}</span>}
      {tip.bubble}
    </span>
  );
}
