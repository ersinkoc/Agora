import { useEffect, useId, useLayoutEffect, useMemo, useRef, useState, useSyncExternalStore } from 'react';
import { useWindowDraft } from './useWindowDraft';
import { keepDraft, keptDraft } from '../net/reloadDrafts';
import { t } from '../i18n';
import { kindLabels, plainText, readKnown } from '../net/agentKinds';
import type { MachineModel } from '../net/view';
import {
  INSTRUCTION_MAX, MAX_KINDS, MAX_PRESETS, NAME_MAX, cleanInstruction, cleanName, kindOk, newPresetId, presetStore,
  type FolderRule, type PresetState, type ReadyPreset,
} from '../readyAgent/presets';
import { plainValue } from './launchSettingsModel';
import { Icon } from './Icon';
import { Button, Pill, SegmentedControl, Tag } from './kit';
import { SettingsBlock, SettingsCard } from './SettingsCard';
import { readyName, type KindChoice } from './StartAgent';

const storage = (): Storage | undefined => { try { return window.localStorage; } catch { return undefined; } };

// The kinds a preset may name (ADR-0096: only kinds a machine knows, installed or listed, never a command line): what the machines list
// now, what this browser heard from them before (Settings → Agents), and the kinds the presets already name.
// `installed`: some machine has it installed (those are offered first; the rest under "More agents").
type Known = Map<string, { name: string; installed: boolean; level?: number }>;
const learn = (into: Known, kinds: readonly { kind: string; name: string; installed: boolean; level?: number }[]) => {
  for (const k of kinds) {
    if (!kindOk(k.kind)) continue;
    const was = into.get(k.kind);
    into.set(k.kind, { name: was?.name ?? plainText(k.name || k.kind, 48), installed: !!was?.installed || k.installed, level: was?.level ?? k.level });
  }
};
// t-5516 step 7: a kind's name as the chips and the summary show it, with how it runs where two known kinds share the name.
const useLabels = (known: Known) => useMemo(() => kindLabels([...known].map(([kind, k]) => ({ kind, name: k.name, level: k.level })),
  (how) => t(`agents-runs-short-${how}`), (name, what) => t('agents-kind-named', { name, what })), [known]);
function useKnownKinds(machines: readonly MachineModel[], loadKinds?: (node: string) => Promise<KindChoice[]>): Known {
  const [known, setKnown] = useState<Known>(() => {
    const out: Known = new Map();
    for (const m of readKnown(storage()).values()) learn(out, m.kinds);
    return out;
  });
  const online = machines.filter((m) => m.online).map((m) => m.id).join('\n');
  useEffect(() => {
    if (!loadKinds) return;
    let live = true;
    for (const node of online.split('\n').filter(Boolean).slice(0, 16)) {
      loadKinds(node).then((list) => {
        if (!live) return;
        setKnown((prev) => { const next = new Map(prev); learn(next, list); return next; });
      }, () => undefined);
    }
    return () => { live = false; };
  }, [online, loadKinds]);
  return known;
}

interface Draft { id: string; name: string; kinds: string[]; folder: FolderRule; model: string; effort: string; instruction: string }

const draftOf = (p: ReadyPreset, id = p.id, name = p.name): Draft => ({
  id, name, kinds: [...p.kinds], folder: p.folder, instruction: p.instruction,
  model: p.settings.find(([k]) => k === 'model')?.[1] ?? '', effort: p.settings.find(([k]) => k === 'effort')?.[1] ?? '',
});

/** Why a draft cannot be saved, as a locale key; undefined when it can. */
export function draftProblem(d: Draft): string | undefined {
  if (!cleanName(d.name)) return 'ready-problem-name';
  if (d.kinds.filter(kindOk).length === 0) return 'ready-problem-kinds';
  if ((d.model && !plainValue(d.model.trim())) || (d.effort && !plainValue(d.effort.trim()))) return 'ready-problem-setting';
  return undefined;
}

/** The preset a draft makes (checked with `draftProblem` first). Other settings an older preset held are kept. */
export function presetOf(d: Draft, before?: ReadyPreset): ReadyPreset {
  const kept = (before?.settings ?? []).filter(([k]) => k !== 'model' && k !== 'effort');
  const settings: [string, string][] = [...(d.model.trim() ? [['model', d.model.trim()] as [string, string]] : []), ...(d.effort.trim() ? [['effort', d.effort.trim()] as [string, string]] : []), ...kept];
  return { id: d.id, name: cleanName(d.name), bundled: false, kinds: d.kinds.filter(kindOk).slice(0, MAX_KINDS), folder: d.folder, settings, instruction: cleanInstruction(d.instruction) };
}

// One preset's editor: its name, its agents in order of preference (chosen from the kinds the machines know), where it works, the
// model and effort it asks for (used only where the agent takes them), and its first message.
type MessageDraft = { text: string; original: string };
function Editor({ draft, scope, current, editing, known, suggested, onSave, onCancel }: {
  draft: Draft; scope: string; current?: ReadyPreset; editing: boolean;
  known: Known; suggested: readonly string[]; onSave: (d: Draft) => void; onCancel: () => void;
}) {
  const [left] = useState(() => keptDraft(scope) as MessageDraft | undefined);
  const [restored, restore] = useState(!!left);
  const [d, setD] = useState(() => left ? { ...draft, instruction: left.text } : draft);
  const [original, setOriginal] = useState(left?.original ?? draft.instruction);
  const [before, setBefore] = useState(current);
  const changed = editing && (!current || current.instruction !== original || JSON.stringify(current) !== JSON.stringify(before));
  const finished = useRef(false);
  useLayoutEffect(() => { keepDraft(scope, undefined); }, [scope]);
  useWindowDraft(scope, () => {
    if (!finished.current && d.instruction !== original) {
      return { key: scope, value: { text: d.instruction, original } satisfies MessageDraft };
    }
  });
  const cancel = () => { finished.current = true; onCancel(); };
  const undo = () => {
    if (changed && !current) { cancel(); return; }
    if (changed && current) {
      setBefore(current);
      setOriginal(current.instruction);
      setD(draftOf(current));
    } else setD({ ...d, instruction: original });
    restore(false);
  };
  const [tried, setTried] = useState(false);
  const id = useId();
  const labels = useLabels(known);
  const problem = draftProblem(d);
  // First the agents a machine has installed, the ones chosen and the ones Helper suggests; every other kind a machine lists (the ACP
  // registry's among them) under "More agents", so the list stays short.
  const all = [...new Set([...d.kinds, ...suggested, ...known.keys()])].filter(kindOk);
  const first = all.filter((k) => known.get(k)?.installed || draft.kinds.includes(k) || suggested.includes(k));
  const more = all.filter((k) => !first.includes(k));
  const chip = (k: string) => {
    const at = d.kinds.indexOf(k);
    return <button key={k} type="button" aria-pressed={at >= 0} data-kind={k} title={k} onClick={() => toggle(k)}
      className={`kit-btn min-h-11 ${at >= 0 ? 'kit-btn--primary' : ''}`}>
      {at >= 0 && <span aria-hidden className="tabular-nums">{at + 1}.</span>}<span dir="auto">{labels.get(k) ?? k}</span>
    </button>;
  };
  const toggle = (k: string) => setD((x) => ({ ...x, kinds: x.kinds.includes(k) ? x.kinds.filter((y) => y !== k) : x.kinds.length < MAX_KINDS ? [...x.kinds, k] : x.kinds }));
  const used = Array.from(d.instruction).length;
  return (
    <form data-ready-editor="" className="set-card__block grid gap-4" onSubmit={(e) => { e.preventDefault(); setTried(true); if (!problem && !changed) { finished.current = true; onSave(d); } }}>
      {(restored || changed) && <div data-ready-draft="" className="flex flex-wrap items-center gap-2 text-sm text-muted">
        <span role="status">{t(changed ? 'ready-draft-changed' : 'ready-draft-kept')}</span>
        <Button type="button" size="sm" onClick={undo}>{t('board-draft-undo')}</Button>
      </div>}
      <label className="grid gap-1.5">
        <span className="text-body font-medium text-ink">{t('ready-field-name')}</span>
        <input value={d.name} maxLength={NAME_MAX} autoFocus className="min-h-11 text-body" onChange={(e) => setD({ ...d, name: e.target.value })} />
      </label>
      <fieldset className="m-0 grid gap-1.5 border-0 p-0">
        <legend className="mb-1.5 p-0 text-body font-medium text-ink">{t('ready-field-agents')}</legend>
        <p id={`${id}-agents`} className="m-0 text-caption text-muted">{t('ready-field-agents-hint')}</p>
        {known.size === 0 && <p className="muted m-0 text-caption">{t('ready-no-kinds')}</p>}
        {first.length > 0 && <div className="flex flex-wrap gap-2" aria-describedby={`${id}-agents`}>{first.map(chip)}</div>}
        {more.length > 0 && <details className="min-w-0">
          <summary className="flex min-h-11 cursor-pointer items-center text-body text-muted">{t('ready-more-kinds', { count: more.length })}</summary>
          <div className="flex flex-wrap gap-2 pt-1">{more.map(chip)}</div>
        </details>}
      </fieldset>
      <div className="grid gap-1.5">
        <span id={`${id}-folder`} className="text-body font-medium text-ink">{t('ready-field-folder')}</span>
        <div><SegmentedControl labelledBy={`${id}-folder`} value={d.folder} onChange={(folder) => setD({ ...d, folder })}
          items={[{ value: 'project', label: t('ready-folder-project') }, { value: 'workspace', label: t('ready-folder-workspace') }]} /></div>
      </div>
      <div className="grid gap-3 sm:grid-cols-2">
        <label className="grid gap-1.5"><span className="text-body font-medium text-ink">{t('ready-field-model')}</span>
          <input value={d.model} maxLength={128} dir="ltr" spellCheck={false} placeholder={t('ready-field-default')} className="min-h-11 font-mono text-body" onChange={(e) => setD({ ...d, model: e.target.value })} /></label>
        <label className="grid gap-1.5"><span className="text-body font-medium text-ink">{t('ready-field-effort')}</span>
          <input value={d.effort} maxLength={128} dir="ltr" spellCheck={false} placeholder={t('ready-field-default')} className="min-h-11 font-mono text-body" onChange={(e) => setD({ ...d, effort: e.target.value })} /></label>
      </div>
      <p className="m-0 -mt-2 text-caption text-muted">{t('ready-field-settings-hint')}</p>
      <label className="grid gap-1.5">
        <span className="text-body font-medium text-ink">{t('ready-field-instruction')}</span>
        <span className="text-caption text-muted">{t('ready-field-instruction-hint')}</span>
        <textarea value={d.instruction} rows={5} maxLength={INSTRUCTION_MAX + 200} dir="auto" className="min-h-32 rounded-s border border-input-line bg-input p-2 text-body text-ink" onChange={(e) => setD({ ...d, instruction: e.target.value })} />
        <span className={`text-caption ${used > INSTRUCTION_MAX ? 'text-danger' : 'text-muted'}`}>{t('ready-field-count', { count: used, max: INSTRUCTION_MAX })}</span>
      </label>
      {tried && problem && <p role="alert" className="m-0 text-body text-danger">{t(problem)}</p>}
      <div className="flex flex-wrap justify-end gap-2">
        <Button className="min-h-11" onClick={cancel}>{t('ready-cancel')}</Button>
        <Button variant="primary" type="submit" disabled={changed} className="min-h-11">{t('ready-save')}</Button>
      </div>
    </form>
  );
}

// Settings → Helper (ADR-0096): the ready agents this browser knows. The bundled one is read only (it can be copied); the person's own can
// be added, changed and removed, and one is the default that "Start Helper" and "Give to an agent" use. Kept in this browser only.
export function ReadyAgentSettings({ machines = [], loadKinds, watching }: { machines?: readonly MachineModel[]; loadKinds?: (node: string) => Promise<KindChoice[]>; watching?: boolean }) {
  const state = useSyncExternalStore(presetStore.subscribe, presetStore.state, presetStore.state);
  const known = useKnownKinds(machines, loadKinds);
  const [editing, setEditing] = useState<{ draft: Draft; before?: ReadyPreset; copyOf?: string } | undefined>();
  const [unsaved, setUnsaved] = useState(false);
  const own = state.presets.filter((p) => !p.bundled).length;
  const save = (next: PresetState) => setUnsaved(!presetStore.set(next));
  const add = (from?: ReadyPreset) => setEditing({ copyOf: from?.id, draft: from ? draftOf(from, newPresetId(state.presets), cleanName(t('ready-copy-name', { name: readyName(from) }))) : { id: newPresetId(state.presets), name: '', kinds: [], folder: 'project', model: '', effort: '', instruction: '' } });
  const current = editing?.before && state.presets.find(p => p.id === editing.before?.id);
  const labels = useLabels(known);
  const suggested = state.presets.find((p) => p.bundled)?.kinds ?? [];
  return (
    <SettingsCard id="helper" icon="plus" title={t('ready-settings-title')} description={t('ready-settings-desc')}
      end={!watching && own < MAX_PRESETS && !editing ? <Button onClick={() => add()}><Icon name="plus" className="size-3.5" />{t('ready-add')}</Button> : undefined}>
      <ul className="set-list" data-ready-list="">
        {state.presets.map((p) => (
          <li key={p.id} className="set-item" data-ready-preset={p.id}>
            <span className="set-item__main">
              <span className="set-item__name"><bdi>{readyName(p)}</bdi>{p.bundled && <> <Tag>{t('ready-built-in')}</Tag></>}</span>
              <span className="flex min-w-0 flex-wrap gap-x-1.5 text-caption text-muted">
                {p.kinds.map((k, i) => <span key={k} className="wrap-anywhere">{i > 0 && ' → '}<bdi>{labels.get(k) ?? k}</bdi>{i === p.kinds.length - 1 && ' ·'}</span>)}
                <span>{t(p.folder === 'workspace' ? 'ready-folder-workspace' : 'ready-folder-project')}{p.settings.length > 0 && ' ·'}</span>
                {p.settings.length > 0 && <span className="wrap-anywhere" dir="ltr">{p.settings.map(([k, v]) => `${k}: ${v}`).join(', ')}</span>}
              </span>
            </span>
            {!watching && <span className="set-item__end">
              {state.defaultId === p.id ? <Pill tone="finished" icon={<Icon name="check" className="size-3" />}>{t('ready-default')}</Pill>
                : <Button size="sm" onClick={() => save({ ...state, defaultId: p.id })}>{t('ready-make-default')}</Button>}
              {p.bundled
                ? own < MAX_PRESETS && <Button variant="ghost" size="sm" aria-label={t('ready-copy-named', { name: readyName(p) })} onClick={() => add(p)}><Icon name="copy" className="size-3.5" />{t('ready-copy')}</Button>
                : <>
                  <Button variant="ghost" size="sm" aria-label={t('ready-edit-named', { name: readyName(p) })} onClick={() => setEditing({ draft: draftOf(p), before: p })}><Icon name="pencil" className="size-3.5" />{t('ready-edit')}</Button>
                  <Button variant="danger-ghost" size="sm" aria-label={t('ready-remove-named', { name: readyName(p) })} onClick={() => save({ presets: state.presets.filter((x) => x.id !== p.id), defaultId: state.defaultId === p.id ? state.presets[0]?.id ?? '' : state.defaultId })}><Icon name="trash" className="size-3.5" />{t('ready-remove')}</Button>
                </>}
            </span>}
          </li>
        ))}
      </ul>
      {/* t-19506: a viewer starts no agent, so a helper is only read here. */}
      {watching && <SettingsBlock><p className="muted m-0" data-ready-watching="">{t('ready-watching')}</p></SettingsBlock>}
      {state.presets.length === 0 && !watching && <SettingsBlock><p className="muted m-0">{t('ready-none-yet')}</p></SettingsBlock>}
      {editing && !watching && <Editor key={editing.draft.id} draft={editing.draft} current={current} editing={!!editing.before}
        scope={JSON.stringify(['helper-message', editing.before?.id, editing.copyOf])} known={known} suggested={suggested} onCancel={() => setEditing(undefined)} onSave={(d) => {
        const preset = presetOf(d, current);
        const at = state.presets.findIndex((p) => p.id === preset.id);
        save({ ...state, presets: at >= 0 ? state.presets.map((p, i) => (i === at ? preset : p)) : [...state.presets, preset] });
        setEditing(undefined);
      }} />}
      {unsaved && <SettingsBlock><p role="status" className="muted m-0">{t('ready-not-kept')}</p></SettingsBlock>}
    </SettingsCard>
  );
}
