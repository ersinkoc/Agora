import { useEffect, useRef, useState } from 'react';
import type { agora } from '../gen/agora.js';
import { type TeamSource } from './teamSource';
import { roleOf } from '../net/team';
import { t } from '../i18n';
import type { TeamRoleName } from '../net/team';
import { rolePreset } from '../net/teamStart';
import { cleanInstruction, INSTRUCTION_MAX } from '../readyAgent/presets';
import { sameProject } from '../terminal/typingGrant';
import { AskDialog } from './AskDialog';
import { Icon, type IconName } from './Icon';

const specialties = {
  developer: ['architect', 'design', 'test'], reviewer: ['audit'], leader: ['release'],
  communications: ['writer'], board_keeper: ['triage'],
} as const satisfies Record<TeamRoleName, readonly string[]>;
const icons: Record<typeof specialties[TeamRoleName][number], IconName> = {
  architect: 'stack', design: 'palette', test: 'code', audit: 'search', release: 'branch', writer: 'pencil', triage: 'board',
};

export function withBrief(role: TeamRoleName, brief: string) {
  const preset = rolePreset(role);
  if (!preset || !brief.trim()) return preset;
  return { ...preset, instruction: cleanInstruction(preset.instruction + '\n\n' + brief) };
}

export const specialistIcons = ['code', 'check', 'board', 'chat', 'stack', 'palette', 'search', 'branch', 'pencil', 'gauge', 'flow', 'files'] satisfies IconName[];
export const specialistIcon = (icon: string | null | undefined) => specialistIcons.find(i => i === icon) ?? 'stack';

export type BriefSource = { project: string; node: string; version: string; send: NonNullable<TeamSource['send']> };

/** A machine's catalogue, or `old` for a machine too old to list it (t-19522). */
type SpecialistData = agora.v1.SpecialistCatalogue.$Properties & { old?: boolean };

function SavedBriefs({ source, role, limit, change }: { source: BriefSource; role: TeamRoleName; limit: number; change: (value: string) => void }) {
  const [data, setData] = useState<SpecialistData>();
  // A saved brief over the limit, waiting for the person's answer, and the button that asked.
  const [long, setLong] = useState<{ text: string; from: HTMLElement }>();
  const [failed, setFailed] = useState(false);
  const [busy, setBusy] = useState(false);
  const busyRef = useRef(false);
  const genRef = useRef(0);
  useEffect(() => () => { genRef.current++; busyRef.current = false; }, []);
  async function load() {
    if (busyRef.current) return;
    busyRef.current = true;
    const gen = ++genRef.current;
    setBusy(true);
    try {
      const ok = await source.send({ node: source.node, body: { specialistRequest: { projectId: source.project, read: true } } }) as agora.v1.CommandOk.$Properties;
      if (genRef.current !== gen) return;
      const result = ok.specialistCatalogue;
      if (!result?.projectId || !sameProject(result.projectId, source.project) || String(result.teamVersion ?? 0) !== source.version) throw new Error();
      setData(result);
    } catch (error) {
      if (genRef.current !== gen) return;
      // t-19522: a machine too old to list them is told as such, never as "No saved specialists".
      if ((error as { code?: string })?.code === 'protocol.capability_missing') setData({ definitions: [], old: true });
      else setFailed(true);
    }
    finally {
      if (genRef.current === gen) {
        busyRef.current = false;
        setBusy(false);
      }
    }
  }
  if (!data) return <button className="ide-chip" type="button" disabled={busy} onClick={() => void load()}>
    <Icon name="stack" />{t(failed ? 'specialists-refresh' : 'specialists-title')}
  </button>;
  const options = data.definitions?.filter(d => roleOf(d.base) === role);
  const use = (text: string) => change(text.slice(0, limit).replace(/[\uD800-\uDBFF]$/, ''));
  return options?.length ? <>{long && <AskDialog question={t('specialists-shorten', { limit })} action={t('start-go-continue')}
    onYes={() => use(long.text)} onClose={() => setLong(undefined)} returnFocus={() => long.from} />}{options.map(d => {
    const text = d.name + '\n' + d.instructions;
    return <button type="button" className="ide-chip" key={String(d.role?.id)} title={d.instructions ?? ''}
      onClick={e => { if (text.length > limit) setLong({ text, from: e.currentTarget }); else use(text); }}><Icon name={specialistIcon(d.icon)} />{d.name}{text.length > limit && '…'}</button>;
  })}</> : <small>{data.old ? t('refused-old-machine', { named: 'no', machine: '' }) : t('specialists-none')}</small>;
}

export function RoleBrief({ role, value, change, source }: { source?: BriefSource; role: TeamRoleName; value: string; change: (value: string) => void }) {
  const limit = INSTRUCTION_MAX - (rolePreset(role)?.instruction.length ?? 0) - 2;
  return <div className="grid min-w-0 gap-2 rounded-m border border-edge bg-surface-0 p-3">
    <strong className="text-sm">{t('brief-title')}</strong>
    <div className="flex flex-wrap gap-1.5">
      {source && role !== 'leader' && <SavedBriefs key={JSON.stringify([source.project, source.node, source.version])}
        source={source} role={role} limit={limit} change={change} />}
      {specialties[role].map(id => {
        const name = t(`brief-${id}`);
        const text = name + '\n' + t(`brief-${id}-text`);
        return <button type="button" key={id} aria-pressed={value === text}
          className="ide-chip h-8 gap-1.5 hover:border-accent aria-pressed:border-accent aria-pressed:bg-accent/15 pointer-coarse:min-h-11"
          onClick={() => change(value === text ? '' : text)}><Icon name={icons[id]} className="size-3.5" />{name}</button>;
      })}
    </div>
    <textarea rows={5} maxLength={limit} value={value} onChange={event => change(event.target.value)}
      aria-label={t('brief-instructions')} placeholder={t('brief-instructions')}
      className="w-full resize-y rounded-s border border-input-line bg-input p-2 text-sm text-ink focus:border-accent" />
    <div className="flex items-start gap-2 text-xs text-muted"><span>{t('brief-hint')}</span><span className="shrink-0 tabular-nums">{value.length} / {limit}</span></div>
  </div>;
}
