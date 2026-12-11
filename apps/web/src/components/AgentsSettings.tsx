import { useEffect, useMemo, useState, type ReactNode } from 'react';
import { t } from '../i18n';
import type { MachineModel } from '../net/view';
import { ago } from '../net/time';
import { groupKinds, isRegistryKind, kindAccent, kindChoices, plainText, readKnown, runsAs, writeKnown, type KindInfo, type KnownKinds } from '../net/agentKinds';
import { kindIcon } from '../net/kindIcons';
import { registryInfo, type RegistryInfo } from '../net/registryCatalog';
import { Icon } from './Icon';
import { InstallDialog, InstallList, type InstallActions } from './AgentInstall';
import { SelfUpdateList, type SelfUpdates } from './AgentSelfUpdate';
import { SelfUpdateAllDialog } from './AgentSelfUpdateAll';
import { canSelfUpdate } from '../net/agentSelfUpdate';
import { canInstallAgents, installable, type InstallFinished, type Package } from '../net/agentInstall';
import { AgentAvatar, Button, KeyValue, Pill, SegmentedControl, Tag, Tooltip } from './kit';
import { labelOf } from './launchChoice';
import { settingName } from './launchSettingsModel';
import { SettingsBlock, SettingsCard } from './SettingsCard';
import { bundledPreset, defaultPreset, presetStore } from '../readyAgent/presets';
import type { KindChoice } from './StartAgent';
import { foundOutsideNote } from './startChoice';

const storage = (): Storage | undefined => { try { return window.localStorage; } catch { return undefined; } };
const toInfo = (k: KindChoice, level: number): KindInfo => ({ kind: k.kind, name: k.name, installed: k.installed, level, program: k.program ?? '', foundOutside: k.foundOutside, settings: k.settings ?? [], options: k.options ?? [], provider: k.provider ?? '' });
// More machines than this are chosen from a list: a segmented control would not fit them.
const SEGMENTS_MAX = 4;

// Settings → Agents: for one machine at a time, the agents it can start as a grid of cards, installed first, then the ones it cannot find
// (dashed). A card says how the agent runs and what it takes; a bolt marks one that offers to act without asking. Opening a card shows the
// rest: the values each setting accepts, its options (the one that skips permission questions labelled), and the program a machine misses.
// Read only: the choices are made when an agent starts (nothing here is saved as a default, and no choice that skips permission
// questions is ever preselected). A machine that is offline shows what it reported last, marked as older.
// ADR-0092: the agents the machine has are listed first; the ones it cannot find follow under "Add an agent", with what the window knows of
// an ACP registry agent (version, licence, repository) and its "Untested" mark. Looking at the list runs nothing and fetches nothing.
export function AgentsSettings({ machines, loadKinds, installs, installsFinished, selfUpdates }: { machines: readonly MachineModel[]; loadKinds: (node: string) => Promise<(KindChoice & { level?: number })[]>; installs?: InstallActions; installsFinished?: readonly InstallFinished[]; selfUpdates?: SelfUpdates }) {
  const [known, setKnown] = useState<Map<string, KnownKinds>>(() => readKnown(storage()));
  const [failed, setFailed] = useState<ReadonlySet<string>>(new Set());
  const [chosen, setChosen] = useState<string | undefined>();
  const online = machines.filter((m) => m.online).map((m) => m.id).join('\n');
  useEffect(() => {
    let live = true;
    for (const node of online.split('\n').filter(Boolean)) {
      loadKinds(node).then((list) => {
        if (!live) return;
        setFailed((f) => { const n = new Set(f); n.delete(node); return n; });
        setKnown((prev) => { const next = new Map(prev); next.set(node, { atMs: Date.now(), kinds: list.map((k) => toInfo(k, k.level ?? 0)) }); writeKnown(storage(), next); return next; });
      }, () => { if (live) setFailed((f) => new Set(f).add(node)); });
    }
    return () => { live = false; };
  }, [online, loadKinds]);
  const machine = machines.find((m) => m.id === chosen) ?? machines[0];
  const name = (m: MachineModel) => plainText(m.name, 24);
  // t-5518 (1): "Update all agents" on every machine that runs agents' own updaters and whose agents this window knows now.
  const fleet = useMemo(() => (selfUpdates ? machines.filter((m) => canSelfUpdate(m) && !failed.has(m.id)).map((m) => ({
    id: m.id, name: m.name,
    kinds: groupKinds(known.get(m.id)?.kinds ?? []).installed.filter((k) => !isRegistryKind(k.kind)).map((k) => ({ kind: k.kind, name: k.name })),
  })).filter((m) => m.kinds.length > 0) : []), [machines, known, failed, selfUpdates]);
  const [updatingAll, setUpdatingAll] = useState(false);
  const picker = machines.length < 2 ? (machine ? <Tag>{name(machine)}</Tag> : undefined)
    : machines.length <= SEGMENTS_MAX ? <SegmentedControl label={t('agents-machine')} value={machine?.id ?? ''} onChange={setChosen} items={machines.map((m) => ({ value: m.id, label: name(m) }))} />
    : (
      <select aria-label={t('agents-machine')} value={machine?.id ?? ''} onChange={(e) => setChosen(e.target.value)}>
        {machines.map((m) => <option key={m.id} value={m.id}>{name(m)}</option>)}
      </select>
    );
  return (
    <SettingsCard icon="terminal" title={t('settings-agents')} description={t('agents-desc')} end={picker}>
      {selfUpdates && fleet.length > 1 && (
        <SettingsBlock>
          <div className="flex flex-wrap items-center justify-between gap-2" data-update-all-agents>
            <p className="muted m-0 text-sm">{t('self-update-all-fleet-desc', { count: fleet.length })}</p>
            <Button size="sm" onClick={() => setUpdatingAll(true)}><Icon name="download" className="size-3.5" />{t('self-update-all')}</Button>
          </div>
        </SettingsBlock>
      )}
      {selfUpdates && updatingAll && <SelfUpdateAllDialog machines={fleet} actions={selfUpdates.actions}
        finished={selfUpdates.finished ?? []} onClose={() => setUpdatingAll(false)} />}
      {machine ? <MachineAgents key={machine.id} machine={machine} known={known.get(machine.id)} failed={failed.has(machine.id)} now={Date.now()} installs={installs} installsFinished={installsFinished ?? []} selfUpdates={selfUpdates} />
        : <SettingsBlock><p className="muted m-0">{t('machines-empty')}</p></SettingsBlock>}
    </SettingsCard>
  );
}

function MachineAgents({ machine, known, failed, now, installs, installsFinished, selfUpdates }: { machine: MachineModel; known: KnownKinds | undefined; failed: boolean; now: number; installs?: InstallActions; installsFinished: readonly InstallFinished[]; selfUpdates?: SelfUpdates }) {
  const groups = useMemo(() => groupKinds(known?.kinds ?? []), [known]);
  const stale = !machine.online || failed;
  // ADR-0096 decision 7: the agents a Helper suggests come first under "Add an agent", marked so: the default Helper's kinds in its
  // order, then the built-in Helper's.
  const presets = presetStore.state();
  const suggested = [...new Set([...(defaultPreset(presets)?.kinds ?? []), ...(bundledPreset()?.kinds ?? [])])];
  const rank = (k: KindInfo) => { const i = suggested.indexOf(k.kind); return i < 0 ? suggested.length : i; };
  // Audit §F: a field finds an agent by its name or kind among both groups; while it holds text the folded group shows its matches.
  const [query, setQuery] = useState('');
  const q = query.trim().toLocaleLowerCase();
  const matches = (k: KindInfo) => !q || `${plainText(k.name || k.kind)} ${k.kind}`.toLocaleLowerCase().includes(q);
  // Audit §F: the public list's agents a machine can start, but nobody tried in Agora, wait in their own folded group.
  const installed = groups.installed.filter((k) => !isRegistryKind(k.kind) && matches(k));
  const untried = groups.installed.filter((k) => isRegistryKind(k.kind) && matches(k));
  const missing = [...groups.missing].filter(matches).sort((a, b) => rank(a) - rank(b));
  // M2.9: the machine's signed list as its InstallList loaded it; a card of a kind that is on it, and installable, offers Install, which
  // opens the same plan and signature as the list's own button.
  const [listed, setListed] = useState<Package[]>([]);
  const [opening, setOpening] = useState<Package>();
  const [reload, setReload] = useState(0);
  const canInstall = !!installs && canInstallAgents(machine);
  const entryOf = (kind: string) => (canInstall ? listed.find((p) => p.name === kind && installable(p)) : undefined);
  return (
    <div className="set-kinds-wrap" aria-label={plainText(machine.name)} role="group">
      {/* ADR-0142: a machine that installs from its own signed list offers it first. */}
      {installs && canInstall && <InstallList machine={machine} actions={installs} finished={installsFinished} onList={setListed} reload={reload} />}
      {installs && opening && <InstallDialog machine={machine} pkg={opening} actions={installs} finished={installsFinished}
        onClose={() => { setOpening(undefined); setReload((n) => n + 1); }} />}
      {/* ADR-0166: a machine that runs agents' own updaters offers Check and Update for the agents it has (not the public list's). */}
      {selfUpdates && canSelfUpdate(machine) && !stale && <SelfUpdateList machine={machine} actions={selfUpdates.actions} log={selfUpdates.log}
        finished={selfUpdates.finished ?? []} kinds={groups.installed.filter((k) => !isRegistryKind(k.kind)).map((k) => ({ kind: k.kind, name: k.name }))} />}
      {stale && known && <p className="m-0"><Pill tone="idle">{t('agents-stale', { when: ago(known.atMs, now) })}</Pill></p>}
      {!known ? <p className="muted m-0" role="status">{t(stale ? 'agents-none-known' : 'agents-loading')}</p>
        : groups.installed.length + groups.missing.length === 0 ? <p className="muted m-0">{t('agents-empty')}</p>
        : <>
          <label className="keys-search set-kinds-find">
            <Icon name="search" className="size-3.5 flex-none text-muted" />
            <input type="search" value={query} onChange={(e) => setQuery(e.target.value)} placeholder={t('agents-find')} aria-label={t('agents-find')} />
          </label>
          {q && installed.length + untried.length + missing.length === 0 && <p className="muted m-0" role="status">{t('agents-find-none')}</p>}
          {installed.length > 0 && <section className="set-kinds-group" aria-labelledby={`here-${machine.id}`}>
            <h4 id={`here-${machine.id}`} className="set-kinds-add__title">{t('agents-group-here')} <span className="set-kinds-add__count">{installed.length}</span></h4>
            <ul className="set-kinds">{installed.map((k) => <KindCard key={k.kind} k={k} />)}</ul>
          </section>}
          {untried.length > 0 && <FoldGroup id={`untried-${machine.id}`} title={t('agents-group-untested')} desc={t('agents-group-untested-desc')} count={untried.length} searching={!!q}>
            <ul className="set-kinds">{untried.map((k) => <KindCard key={k.kind} k={k} />)}</ul>
          </FoldGroup>}
          {missing.length > 0 && <FoldGroup id={`add-${machine.id}`} title={t('agents-group-add')} desc={t('agents-group-add-desc')} count={missing.length} searching={!!q}>
            <ul className="set-kinds">{missing.map((k) => {
              const entry = entryOf(k.kind);
              return <KindCard key={k.kind} k={k} os={machine.os} suggested={suggested.includes(k.kind)} onInstall={entry ? () => setOpening(entry) : undefined} />;
            })}</ul>
          </FoldGroup>}
        </>}
    </div>
  );
}

/** A group of agents a person rarely needs (audit §F): the ones not tried in Agora yet, and the ones a machine cannot find. Folded with
 *  their count, so the agents in use come first; while a search holds text the group is shown open with its matches. */
function FoldGroup({ id, title, desc, count, searching, children }: { id: string; title: string; desc: string; count: number; searching: boolean; children: ReactNode }) {
  const head = <>
    <h4 id={id} className="set-kinds-add__title">{title} <span className="set-kinds-add__count">{count}</span></h4>
    <p className="muted m-0">{desc}</p>
  </>;
  if (searching) return <section className="set-kinds-add" aria-labelledby={id}><div className="set-kinds-add__head">{head}</div>{children}</section>;
  return (
    <details className="set-kinds-add set-kinds-fold" aria-labelledby={id}>
      <summary className="set-kinds-add__head set-kinds-fold__head"><Icon name="chevron" className="set-kinds-fold__chev size-3.5" /><span className="grid gap-0.5">{head}</span></summary>
      {children}
    </details>
  );
}

/** The link text of a repository or site: its address without the scheme, shortened. */
const linkText = (href: string) => plainText(href.replace(/^https:\/\//, '').replace(/\/$/, ''), 40);

/** What the window knows of an ACP registry agent, as key–value rows. */
function registryFacts(reg: RegistryInfo) {
  const link = (href: string) => <a href={href} target="_blank" rel="noopener noreferrer" className="set-kind__link">{linkText(href)}</a>;
  return [
    { label: t('agents-version'), value: reg.version, mono: true },
    // ADR-0092 open question 3: the licence's own text is a link, never bundled.
    ...(reg.license ? [{ label: t('agents-license'), value: reg.licenseUrl ? <a href={reg.licenseUrl} target="_blank" rel="noopener noreferrer" className="set-kind__link">{reg.license}</a> : reg.license }] : []),
    ...(reg.repository ? [{ label: t('agents-repository'), value: link(reg.repository) }] : []),
    ...(!reg.repository && reg.website ? [{ label: t('agents-website'), value: link(reg.website) }] : []),
    { label: t('agents-source'), value: t('agents-source-registry') },
  ];
}

function KindCard({ k, os, suggested, onInstall }: { k: KindInfo; os?: string; suggested?: boolean; onInstall?: () => void }) {
  const { settings, options } = kindChoices(k);
  const untested = isRegistryKind(k.kind);
  const reg = registryInfo(k.kind);
  const outside = foundOutsideNote(k, os);

  const how = runsAs(k.level);
  const name = plainText(k.name || k.kind);
  const skips = options.some((o) => o.skipsPermissions);
  const caption = [
    // M2.9: first, so a collapsed card that is cut short at its width still says it can be installed from the list.
    ...(onInstall ? [t('agents-on-list')] : []),
    // How it runs, on every card; its settings once it is installed. "Not installed" is the Add group's own line, not each card's (t-5503:
    // with it, "Not installed · Not tried yet" was cut at 1280).
    t(`agents-runs-short-${how}`),
    ...(k.installed ? settings.map((s) => plainText(settingName(s, t), 24)) : []),
    // ADR-0092: the mark of an ACP registry kind, on the card's face, in words.
    ...(untested ? [t('agents-untested')] : []),
    ...(suggested ? [t('agents-suggested-helper')] : []),
  ].join(' · ');
  const facts = [
    { label: t('agents-kind'), value: plainText(k.kind, 32), mono: true },
    { label: t('agents-runs'), value: t(`agents-runs-${how}`) },
    ...settings.map((s) => ({
      label: plainText(settingName(s, t), 24),
      value: `${s.values.length > 0 ? s.values.slice(0, 8).map((v) => plainText(v, 24)).join(', ') : t('agents-setting-any')}${s.defaultValue ? ` · ${t('agents-setting-default', { value: plainText(s.defaultValue, 24) })}` : ''}`,
    })),
    ...(options.length > 0 ? [{
      label: t('agents-options'),
      value: <span className="flex min-w-0 flex-wrap gap-x-3 gap-y-0.5">{options.map((o) => <span key={o.id} className={o.skipsPermissions ? 'text-danger' : undefined}>{plainText(labelOf(o, t), 32)}{o.skipsPermissions ? ` (${t('agents-option-skips')})` : ''}</span>)}</span>,
    }] : []),
    ...(reg ? registryFacts(reg) : []),
  ];
  return (
    <li className={`set-kind${k.installed ? '' : ' set-kind--missing'}`}>
      <details>
        <summary className="set-kind__face">
          <AgentAvatar accent={kindAccent(k.kind)} kind={name} icon={kindIcon(k.kind)} />
          <span className="set-kind__name"><span className="set-kind__title">{name}</span><span className={`set-kind__caption${k.installed ? '' : ' whitespace-normal'}`}>{caption}</span></span>
          {skips && (
            <Tooltip text={t('agents-offers-skip')}>
              <span role="img" aria-label={t('agents-offers-skip')} className="set-risk"><Icon name="bolt" className="size-3.5" /></span>
            </Tooltip>
          )}
          <Icon name="chevron" className="set-kind__chev size-3.5" />
        </summary>
        <div className="set-kind__more">
          <KeyValue items={facts} />
          {onInstall && <p className="m-0 flex flex-wrap items-center gap-2">
            <Button size="sm" variant="primary" onClick={onInstall}>{t('agents-install-from-list')}</Button>
            <span className="muted text-sm">{t('agents-install-from-list-desc')}</span>
          </p>}
          {outside ? <p className="muted m-0">{t(...outside)}</p>
            : !k.installed && k.program && <p className="muted m-0">{t('agents-program-missing', { program: plainText(k.program, 32) })}</p>}
          {untested && <p className="muted m-0">{t('agents-untested-desc')}</p>}
          {reg && reg.runs !== 'binary' && <p className="muted m-0">{t('agents-runs-fetch', { program: reg.runs })}</p>}
        </div>
      </details>
    </li>
  );
}
