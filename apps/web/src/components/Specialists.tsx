import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import { useWindowDraft } from './useWindowDraft';
import { keepDraft, keptDraft } from '../net/reloadDrafts';
import { answerLost } from '../net/requestKey';
import { mayHaveHappened } from '../net/errorText';
import { agentChoice, type FlowTeam } from '../flows/flowSource';
import { visible } from '../net/hidden';
import { t } from '../i18n';
import type { agora } from '../gen/agora.js';
import type { AgentTileModel } from '../model';
import { roleOf, runBytes, runHex, TEAM_ROLES, WIRE_ROLE, type TeamV, type TeamRow } from '../net/team';
import { uint64 } from '../net/teamActions';
import { sameProject } from '../terminal/typingGrant';
import { AskDialog } from './AskDialog';
import { Icon } from './Icon';
import { type TeamSource } from './teamSource';
import { Button } from './kit';

import { specialistIcons as icons, specialistIcon as badge } from './RoleBrief';

type Catalogue = agora.v1.SpecialistCatalogue.$Properties;
type Definition = agora.v1.SpecialistDefinition.$Properties;
type Request = agora.v1.SpecialistRequest.$Properties;
type Props = { project: string; node: string; version: string; rows: TeamRow<AgentTileModel>[]; send: NonNullable<TeamSource['send']> };
const field = 'rounded-s border border-input-line bg-input p-2 text-sm text-input-ink min-w-0';


type Answer = 'saved' | 'refused' | 'uncertain';
type LeftDraft = { draft: Definition; uncertain: boolean; pending?: Promise<Answer> };
const blank = (): Definition => ({ base: WIRE_ROLE.developer, icon: 'code' });

export default function Specialists(props: Props) {
  const scope = JSON.stringify(['specialist', props.node, props.project]);
  return <Editor key={scope} {...props} scope={scope} />;
}

function Editor({ project, node, version, rows, send, scope }: Props & { scope: string }) {
  const [data, setData] = useState<Catalogue>();
  const [left] = useState(() => keptDraft(scope) as LeftDraft | undefined);
  const [draft, setDraft] = useState<Definition | undefined>(left?.draft);
  const [restored, restore] = useState(!!left);
  const [uncertain, setUncertain] = useState(!!left?.uncertain);
  const [pending, setPending] = useState(left?.pending);
  const dirty = useRef(!!left);
  const reset = (next?: Definition) => {
    dirty.current = false;
    restore(false);
    setUncertain(false);
    setDraft(next);
  };
  // A change that clears assignments, waiting for the person's answer, and the button that asked.
  const [asked, setAsked] = useState<{ action: Request; from: HTMLElement | null }>();
  const [busy, setBusy] = useState(false);
  const [unsupported, setUnsupported] = useState(false);
  const [failed, setFailed] = useState(false);
  const [refresh, reload] = useState(0);
  const busyRef = useRef(false);
  const genRef = useRef(0);
  useLayoutEffect(() => { keepDraft(scope, undefined); }, [scope]);
  useWindowDraft(scope, () => {
    if (draft && dirty.current) return { key: scope, value: { draft, uncertain, pending } satisfies LeftDraft };
  });
  useEffect(() => {
    genRef.current++;
    busyRef.current = false;
    setBusy(false);
    if (dirty.current) restore(true);
    setAsked(undefined);
    return () => { genRef.current++; busyRef.current = false; };
  }, [node, project, version]);
  const sendNow = useRef(send);
  useEffect(() => { sendNow.current = send; }, [send]);
  const request = async (action: Request) => {
    const reply = await sendNow.current({ node, body: { specialistRequest: {
      projectId: project, expectedTeamVersion: uint64(version), ...action,
    } } }) as agora.v1.CommandOk.$Properties;
    const c = reply.specialistCatalogue;
    if (!c || !c.projectId || !sameProject(c.projectId, project)) throw new Error();
    return c;
  };
  useEffect(() => {
    let current = true;
    setFailed(false);
    setUnsupported(false);
    void request({ read: true }).then(c => { if (current) setData(c); }, error => {
      if (!current) return;
      if (error?.code === 'protocol.capability_missing') setUnsupported(true);
      else setFailed(true);
    });
    return () => { current = false; };
  }, [node, project, version, refresh]);
  // The same reply follows a pending draft across team revisions and reopening this editor.
  useLayoutEffect(() => {
    if (!pending) return;
    let active = true;
    void pending.then(answer => {
      if (!active) return;
      busyRef.current = false;
      setPending(undefined);
      if (answer === 'saved') {
        reset();
        reload(n => n + 1);
      } else {
        restore(true);
        if (answer === 'uncertain') setUncertain(true);
        setFailed(true);
      }
    });
    return () => { active = false; };
  }, [pending]);
  if (unsupported) return null;
  const ready = !!data && String(data.teamVersion ?? 0) === version && !busy && !pending;
  async function save(action: Request) {
    if (!ready || busyRef.current) return;
    busyRef.current = true;
    if (draft && (action.create || action.edit)) {
      dirty.current = true;
      setAsked(undefined);
      setFailed(false);
      const reply = request(action).then<Answer, Answer>(() => 'saved', error =>
        answerLost(error ?? {}) || mayHaveHappened(error) ? 'uncertain' : 'refused');
      setPending(reply);
      // If nobody is looking, settle only this exact submission. Lock and later drafts win.
      void reply.then(answer => {
        const kept = keptDraft(scope) as LeftDraft | undefined;
        if (kept?.pending !== reply) return;
        keepDraft(scope, answer === 'saved' ? undefined : { draft, uncertain: uncertain || answer === 'uncertain' });
      });
      return;
    }
    const gen = ++genRef.current;
    setBusy(true);
    setFailed(false);
    try {
      await request(action);
      if (genRef.current !== gen) return;
      reset();
      reload(n => n + 1);
    } catch {
      if (genRef.current === gen) setFailed(true);
    } finally {
      if (genRef.current === gen) {
        busyRef.current = false;
        setBusy(false);
      }
    }
  }
  const agentLabel = (row?: TeamRow<AgentTileModel>) => row?.agent
    ? t('flow-part-who', { agent: visible(row.agent.name), machine: visible(row.agent.machine) })
    : t('team-state-offline');
  const current = draft?.role ? data?.definitions?.find(d => String(d.role?.id) === String(draft.role?.id)) : blank();
  const changed = ready && !!draft?.role && String(current?.role?.revision) !== String(draft.role.revision);
  const bytes = new TextEncoder().encode(draft?.instructions ?? '').length;
  return <section data-specialists="" className="grid min-w-0 gap-3 rounded-m border border-edge bg-surface-1 p-3 text-sm" aria-busy={busy || !!pending}>
    <div className="flex flex-wrap items-center justify-between gap-2">
      <strong className="flex items-center gap-2"><Icon name="stack" />{t('specialists-title')}</strong>
      <Button disabled={!ready || !!draft || (data?.definitions?.length ?? 0) >= 32}
        onClick={() => reset(blank())}>{t('specialists-add')}</Button>
    </div>
    {failed && <div role="alert">{t('specialists-error')}</div>}
    {(failed || (!ready && data && !busy && !pending)) && <Button onClick={() => reload(n => n + 1)}>{t('specialists-refresh')}</Button>}
    {asked && <AskDialog question={t('specialists-confirm')} action={t(asked.action.remove ? 'layout-delete' : 'layout-save')} danger={!!asked.action.remove}
      onYes={() => void save(asked.action)} onClose={() => setAsked(undefined)} returnFocus={() => asked.from} />}
    {draft && pending && <div data-specialist-pending="" className="grid min-w-0 gap-2">
      <span role="status">{t('specialists-saving')}</span>
      <p dir="auto" className="m-0 break-words">{visible(draft.name ?? '')}</p>
      <p dir="auto" className="m-0 max-h-40 overflow-auto whitespace-pre-wrap break-words">{visible(draft.instructions ?? '')}</p>
    </div>}
    {draft && !pending && <form className="grid min-w-0 gap-2" onChange={() => { dirty.current = true; }} onSubmit={e => {
      e.preventDefault();
      if (!ready || changed) return;
      if (draft.role) setAsked({ action: { edit: draft }, from: e.currentTarget.querySelector<HTMLElement>('[type=submit]') });
      else void save({ create: draft });
    }}>
      {(restored || changed || uncertain) && <div data-specialist-draft="" className="flex flex-wrap items-center gap-2 text-muted">
        <span role="status">{t(changed ? 'specialists-draft-changed' : uncertain ? 'specialists-draft-uncertain' : 'specialists-draft')}</span>
        <Button size="sm" type="button" disabled={!ready} onClick={() => reset(current)}>{t('board-draft-undo')}</Button>
      </div>}
      <p className="m-0 text-xs text-muted">{t('specialists-help')}</p>
      <div className="flex flex-wrap gap-2">
        <input required className={field + ' grow'} maxLength={48} aria-label={t('layout-save-name')} placeholder={t('layout-save-name')}
          value={draft.name ?? ''} onChange={e => setDraft({ ...draft, name: e.target.value })} />
        <select className={field} aria-label={t('team-role-label')} value={draft.base ?? 0}
          onChange={e => setDraft({ ...draft, base: Number(e.target.value) })}>
          {TEAM_ROLES.filter(r => r !== 'leader').map(r => <option key={r} value={WIRE_ROLE[r]}>{t(`team-role-${r}`)}</option>)}
        </select>
      </div>
      <div role="group" aria-label={t('specialists-icon')} className="flex flex-wrap gap-1">
        {icons.map(icon => <button key={icon} type="button" aria-label={t(`specialists-icon-${icon}`)}
          className={field + ' grid place-items-center pointer-coarse:size-[var(--tap)] max-md:size-[var(--tap)]' + (draft.icon === icon ? ' ring-2 ring-accent' : '')} aria-pressed={draft.icon === icon}
          onClick={() => { dirty.current = true; setDraft({ ...draft, icon }); }}><Icon name={icon} /></button>)}
      </div>
      <textarea required rows={6} className={field} aria-label={t('specialists-instructions')} placeholder={t('specialists-instructions')}
        value={draft.instructions ?? ''} onChange={e => setDraft({ ...draft, instructions: e.target.value })} />
      <div className="flex flex-wrap items-center justify-end gap-2">
        <small className="me-auto text-muted">{bytes} / 8192 B</small>
        <Button type="button" disabled={busy} onClick={() => reset()}>{t('team-cancel')}</Button>
        <Button variant="primary" type="submit" disabled={!ready || changed || bytes > 8192 || !draft.name?.trim() || !draft.instructions?.trim()}>{t('layout-save')}</Button>
      </div>
    </form>}
    {data?.definitions?.map(d => {
      const base = roleOf(d.base);
      const assigned = data.assignments?.filter(a => String(a.role?.id) === String(d.role?.id) && String(a.role?.revision) === String(d.role?.revision)) ?? [];
      const available = rows.filter(r => r.state === 'live' && r.member.role === base && r.member.boundRun &&
        !data.assignments?.some(a => runHex(a.runId) === r.member.boundRun && a.agent?.nodeId === r.member.identity.node));
      return <article key={String(d.role?.id)} className="grid min-w-0 gap-2 rounded-m border border-edge bg-surface-0 p-3">
        <div className="flex flex-wrap items-center gap-2">
          <strong className="inline-flex min-w-0 items-center gap-1.5 rounded-s bg-surface-2 px-2 py-1"><Icon name={badge(d.icon)} /><bdi className="min-w-0 break-words">{visible(d.name ?? '')}</bdi></strong>
          <small className="me-auto text-muted">{t(`team-role-${base}`)}</small>
          <Button disabled={!ready || !!draft} onClick={() => reset(d)}>{t('ready-edit')}</Button>
          <Button variant="danger-ghost" disabled={!ready || !!draft} onClick={e => setAsked({ action: { remove: d.role }, from: e.currentTarget })}>{t('layout-delete')}</Button>
        </div>
        <p className="m-0 max-h-40 overflow-auto whitespace-pre-wrap break-words text-muted" dir="auto">{visible(d.instructions ?? '')}</p>
        {assigned.map(a => <div key={JSON.stringify([a.agent?.nodeId, a.agent?.agentId])} className="flex flex-wrap items-center gap-2">
          <span className="me-auto min-w-0 break-words">{agentLabel(rows.find(({ member: m }) =>
            m.identity.node === a.agent?.nodeId && m.identity.agent === a.agent?.agentId &&
            m.identity.firstRun === runHex(a.agent?.firstRunId) && m.boundRun === runHex(a.runId)))}</span>
          <Button disabled={!ready || !!draft} onClick={() => void save({ clear: a })}>{t('specialists-unassign')}</Button>
        </div>)}
        {!!available.length && <select className={field} aria-label={t('specialists-assignee')} disabled={!ready || !!draft} value=""
          onChange={e => {
            const member = available[Number(e.target.value)]?.member;
            if (!member) return;
            const { identity: id, boundRun } = member;
            if (boundRun) void save({ assign: { role: d.role, runId: runBytes(boundRun), agent: {
              nodeId: id.node, agentId: id.agent, firstRunId: runBytes(id.firstRun),
            } } });
          }}>
          <option value="" disabled>{t('specialists-assignee')}</option>
          {available.map((r, i) => <option key={i} value={i}>{agentLabel(r)}</option>)}
        </select>}
      </article>;
    })}
  </section>;
}

// Retain the exact assignment for specialist flows. Ordinary flows still name just the agent.
export async function assignmentLabels(send: Props['send'], team: TeamV) {
  const ok = await send({ node: team.writer, body: { specialistRequest: {
    projectId: team.projectId, read: true,
  } } }) as agora.v1.CommandOk.$Properties;
  const data = ok.specialistCatalogue;
  const result = new Map<string, { name: string; base: TeamV['members'][number]['role']; icon: ReturnType<typeof badge>; instructions: string; id: string; revision: string; run: string }>();
  if (!data?.projectId || !sameProject(data.projectId, team.projectId) || String(data.teamVersion) !== team.version) return result;
  for (const a of data.assignments ?? []) {
    const member = team.members.find(m => m.identity.node === a.agent?.nodeId &&
      m.identity.agent === a.agent?.agentId && m.identity.firstRun === runHex(a.agent?.firstRunId));
    if (!member?.boundRun || member.boundRun !== runHex(a.runId)) continue;
    const d = data.definitions?.find(d => d.role && a.role && String(d.role.id) === String(a.role.id)
      && String(d.role.revision) === String(a.role.revision) && roleOf(d.base) === member.role);
    if (d?.name && d.role) result.set(agentChoice(member.identity), {
      id: String(d.role.id), revision: String(d.role.revision), run: member.boundRun,
      name: d.name, base: member.role, icon: badge(d.icon), instructions: d.instructions ?? '',
    });
  }
  return result;
}

type Candidate = FlowTeam['agents'][number];

export type Assignments = Awaited<ReturnType<typeof assignmentLabels>>;
const current = (names: Assignments, a: Candidate) => a.running && a.firstRun
  ? names.get(agentChoice(a)) : undefined;

export function assignmentOptions(names: Assignments) {
  return { names, Picker: SpecialistPicker, label: (a: Candidate) => [a.name, current(names, a)?.name].filter(Boolean).join(' · ') };
}

export function SpecialistPicker({ names, agents, slot, selected, disabled, choose }: {
  names: Assignments;
  agents: FlowTeam['agents'];
  slot: string;
  selected: Pick<Candidate, 'node' | 'agent' | 'firstRun'> | undefined;
  disabled: boolean;
  choose: (value: string) => void;
}) {
  const role = TEAM_ROLES.find(r => r === slot.replace(/-/g, '_'));
  const specialists = agents.flatMap(agent => {
    const brief = current(names, agent);
    return brief && (!role || role === brief.base) ? [{ agent, brief }] : [];
  });
  const active = specialists.find(({ agent: a }) => a.node === selected?.node &&
    a.agent === selected.agent && a.firstRun === selected.firstRun);
  return <>
    {specialists.length > 0 && <span className="flex w-full flex-wrap gap-1" role="group" aria-label={t('specialists-title')}>
      {specialists.map(({ agent, brief }) => <button key={agentChoice(agent)}
        type="button" disabled={disabled} aria-pressed={active?.agent === agent}
        className="inline-flex min-w-0 max-w-full items-center gap-1 rounded-m border border-edge bg-surface-1 px-2 py-1 text-ink hover:border-accent aria-pressed:border-accent aria-pressed:text-accent pointer-coarse:min-h-11"
        title={visible([brief.name, agent.name, agent.machine].join(' · '))}
        onClick={() => choose(agentChoice(agent))}>
        <Icon name={brief.icon} /><span className="truncate">{visible(brief.name)} · {visible(agent.name)}</span>
      </button>)}
    </span>}
    {active && <details className="w-full" key={JSON.stringify(selected)}>
      <summary className="cursor-pointer text-accent">{t('team-role-about')} · {visible(active.brief.name)}</summary>
      <div className="my-1 max-h-40 overflow-auto whitespace-pre-wrap break-words rounded-m border border-edge bg-surface-1 p-2 text-sm text-ink" dir="auto">{visible(active.brief.instructions)}</div>
    </details>}
  </>;
}
