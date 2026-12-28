import { DropMenu, PictureChoice } from './Choices';
import { useState, type ReactNode } from 'react';
import { GitHubDraftEditor } from '../ProjectGitHubDrafts';
import { t } from '../../i18n';
import { AGENT_COLOUR_NAMES } from '../../themes/tokens';
import { Icon, type IconName } from '../Icon';
import { registryInfo } from '../../net/registryCatalog';
import { TEAM_ROLES } from '../../net/team';
import { AgentAvatar, AppliesTo, BrandMark, BulkBar, Button, Callout, Card, CopyChip, DetailTabs, EmptyState, FilterField, KeyValue, ListGroup, ListRow, Meter, Priority, SectionHead, Segments, Tile, Pill, RoleBadge, SegmentedControl, SettingRow, StateRing, StatTile, StatusMark, StatusPill, Tag, Toggle, Tooltip, useRowChoice, type ButtonVariant } from '.';
import { MainHead } from '../../shell/mainHead';
import { AgentUseBreakdown, AgentUseFigure } from '../AgentUse';
import type { AgentResourcesV } from '../../net/agentResources';
import type { TypingLostGate } from '../../terminal/source';
import { TypingLost } from '../../terminal/TypingLost';

// The widget kit in every state, for the gallery (one per theme panel). Demo data only; nothing here is sent anywhere.
const VARIANTS: ButtonVariant[] = ['primary', 'secondary', 'ghost', 'danger', 'danger-ghost'];
const KINDS = ['claude-code', 'codex', 'gemini', 'wrongstack', 'opencode', 'aider', 'goose'];
const GROUPS = ['machine', 'project', 'kind', 'state'] as const;
type Group = (typeof GROUPS)[number];

function Section({ title, children }: { title: string; children: ReactNode }) {
  return <div className="kit-gallery__group"><h3 className="m-0 text-caption font-semibold text-muted">{title}</h3>{children}</div>;
}
const Row = ({ children }: { children: ReactNode }) => <div className="kit-gallery__row">{children}</div>;

// A place's list and a thing's detail (ADR-0024 Amendment C): the chips, the overview row, groups, the bulk bar; the detail's head, its
// sections (Settings last; a narrow row scrolls with a fade) and an "Applies to" line. Demo data only.
type Chip = 'all' | 'active' | 'mine';
type Part = 'overview' | 'tasks' | 'team' | 'workspaces' | 'github' | 'settings';
const TAB_ICON: Partial<Record<Part, IconName>> = { overview: 'info', tasks: 'check', settings: 'settings' };
function ListsAndDetails() {
  const [chip, setChip] = useState<Chip>('all');
  const [tab, setTab] = useState<Part>('overview');
  const choice = useRowChoice(['login-fix', 'api-tests']);
  const tabs = (['overview', 'tasks', 'team', 'workspaces', 'github', 'settings'] as const).map((id) => ({
    id, icon: TAB_ICON[id], settings: id === 'settings', count: id === 'tasks' ? 3 : undefined,
    label: t(id === 'overview' ? 'kit-sample-overview' : id === 'settings' ? 'kit-sample-settings' : `projects-tab-${id}`),
  }));
  const folder = <Icon name="folder" className="size-4 text-muted" />;
  return <div className="kit-gallery__lists">
    <div className="kit-gallery__list">
      <SegmentedControl variant="chips" label={t('kit-sample-show')} value={chip} onChange={setChip}
        items={(['all', 'active', 'mine'] as const).map((value) => ({ value, label: t(`kit-sample-${value}`) }))} />
      <ListRow overview leading={<Icon name="stack" className="size-4 text-muted" />} label={t('shell-all-projects')} sub={t('kit-sample-tasks-open', { count: 9, doing: 3 })} onClick={() => {}} />
      <ListGroup label={t('kit-sample-active')} count={2} />
      <ListRow current leading={folder} label="login-fix" sub={t('kit-sample-tasks-open', { count: 6, doing: 2 })} onClick={() => choice.toggle('login-fix')} />
      <ListRow leading={folder} label="api-tests" sub={t('kit-sample-tasks-open', { count: 3, doing: 1 })} onClick={() => choice.toggle('api-tests')} />
      <ListGroup label={t('kit-sample-quiet')} count={3} />
      <BulkBar count={choice.chosen.size} onClear={choice.clear}><Button size="sm">{t('kit-sample-accept-all')}</Button></BulkBar>
    </div>
    <div className="kit-gallery__detail">
      <MainHead lead={<AgentAvatar accent="var(--agent-teal)" kind="claude" />} title="login-fix" state={<StatusPill state="working" />}
        facts={t('kit-sample-tasks-open', { count: 6, doing: 2 })} action={<Button variant="primary" size="sm">{t('action-start-agent')}</Button>} />
      <DetailTabs label={t('kit-sample-tabs')} tabs={tabs} current={tab} onSelect={setTab} />
      <div className="max-w-[16rem]"><DetailTabs label={t('kit-sample-tabs')} tabs={tabs} current="settings" onSelect={setTab} /></div>
      {tab === 'github' && <GitHubDraftEditor scope="gallery" target={{ number: 7, pull: false }} busy={false} ready={false}
        onCancel={() => setTab('overview')} onSave={async () => false} />}
      <AppliesTo scope={t('kit-sample-this-machine')} wider={<a href="#/settings/agents">{t('kit-sample-every-machine')}</a>} />
    </div>
  </div>;
}

// The Popover (t-11669 step 3): its panel drawn in place with a long title and the children list, and the figure whose press opens the real
// one. A fixed clock keeps the words still. Demo data only.
const POPOVER_NOW = 1_800_000_000_000;
const POPOVER_USE: AgentResourcesV = {
  cpuPermille: 124, memoryBytes: 1_288_490_188, memoryPeakBytes: 1_717_986_918, processes: 7, outliving: 1, atMs: POPOVER_NOW - 8_000,
  children: [{ name: 'cargo test -p agora-node --all-features --no-fail-fast', ageS: 312, cpuPermille: 86 }, { name: 'rust-analyzer', ageS: 1840, cpuPermille: 21 }, { name: 'node', ageS: 95, cpuPermille: 4 }],
  history: [20, 40, 80, 120, 90, 60, 110, 124],
};
const lostSample: TypingLostGate = { state: () => 'maybe', subscribe: () => () => {}, dismiss: () => {} };

function Popovers() {
  const name = 'claude-code · amber on a machine with a long name';
  // The control first and the panel under it, both at the start: where the real one opens. Drawn in place, the panel is held to its
  // column (a column that never grows past the gallery, and `max-w-full`), not to the window as the real, fixed one is: at 300 px the
  // window's width minus its margins is wider than the column, and the page would scroll sideways (e2e-chat-touch).
  return <div className="grid grid-cols-[minmax(0,1fr)] justify-items-start gap-1.5">
    <AgentUseFigure name={name} resources={POPOVER_USE} cpuCount={8} now={POPOVER_NOW} className="info-cell flex cursor-pointer items-center tabular-nums hover:text-ink pointer-coarse:min-h-11" />
    <div className="kit-popover max-w-full" data-kit-popover=""><AgentUseBreakdown name={name} resources={POPOVER_USE} cpuCount={8} now={POPOVER_NOW} helpers={2} /></div>
  </div>;
}

function Groups({ by, onBy }: { by: Group; onBy: (g: Group) => void }) {
  return <SegmentedControl label={t('fleet-group-by')} items={GROUPS.map((g) => ({ value: g, label: t(`fleet-group-${g}`) }))} value={by} onChange={onBy} />;
}

export function KitGallery() {
  const [scheme, setScheme] = useState<'dark' | 'light'>('dark');
  const [group, setGroup] = useState<'agent' | 'column' | 'machine'>('column');
  const [by, setBy] = useState<Group>('machine');
  const [notify, setNotify] = useState(true);
  const [free, setFree] = useState(true);
  const [pressed, setPressed] = useState(true);
  const [query, setQuery] = useState('');
  return (
    <section className="kit-gallery" data-kit aria-label={t('kit-title')}>
      <h2 className="kit-gallery__title">{t('kit-title')}</h2>
      <Section title={t('kit-mark')}>
        <Row>{(['s', 'm', 'l', 'xl'] as const).map((size) => <BrandMark key={size} size={size} />)}</Row>
      </Section>
      <Section title={t('kit-buttons')}>
        {(['md', 'sm'] as const).map((size) => (
          <Row key={size}>{VARIANTS.map((v) => <Button key={v} variant={v} size={size}>{t(v.startsWith('danger') ? (v === 'danger' ? 'kit-sample-forget' : 'device-remove') : v === 'primary' ? 'action-start-agent' : v === 'ghost' ? 'fleet-filter-clear' : 'action-open')}</Button>)}
            <Button size={size} disabled>{t('action-open')}</Button></Row>
        ))}
        <SectionHead title={t('board-review-label')} level={4} hint={t('board-review-on-now')}
          tile={<Tile icon="folder" colour="violet" />} actions={[
            <Button key="back" variant="soft">{t('board-review-return')}</Button>,
            <Button key="yes" variant="tint">{t('board-review-accept')}</Button>,
          ]} />
      </Section>
      <Section title={t('theme-label')}>
        <PictureChoice label={t('theme-label')} value={scheme} onChange={setScheme}
          items={(['dark', 'light'] as const).map(value => ({
            value, label: t(`theme-${value}`),
            picture: <span data-theme={value} className="kit-gallery__scheme"><i /><i /><i /></span>,
          }))} />
        <Row><DropMenu label={t('board-group-label')} value={group} onChange={setGroup}
          items={(['column', 'agent', 'machine'] as const).map(value => ({ value, label: t(`board-group-${value}`) }))} /></Row>
      </Section>
      <Section title={t('kit-states')}>
        <Row>
          {(['working', 'needs-you', 'finished', 'idle', 'unknown'] as const).map((s) => <StatusPill key={s} state={s} />)}
          <StatusPill state="finished" failed />
        </Row>
        <Row><Pill tone="finished">{t('machine-online')}</Pill><Pill>{t('machine-offline')}</Pill><Pill tone="accent">{t('kit-sample-shared')}</Pill><Tag>Linux</Tag><Tag mono>0.3.34</Tag><Tag mono>fix/login</Tag></Row>
      </Section>
      <Section title={t('cards-preset-watch')}>
        <Meter label={t('machine-ram')} percent={46} />
        <Meter label={t('usage-machine-disk')} percent={86} />
        <Segments label={t('agent-tasks')} done={3} total={5} />
      </Section>
      <Section title={t('board-task-field-priority')}>
        <Row>{([1, 2, 3, 4] as const).map(level => <Priority key={level} level={level} />)}</Row>
      </Section>
      <Section title={t('kit-avatars')}>
        <Row>
          {AGENT_COLOUR_NAMES.map((c, i) => <AgentAvatar key={c} accent={`var(--agent-${c})`} kind={KINDS[i] ?? c} />)}
          <AgentAvatar accent="var(--agent-amber)" kind="claude" size="s" />
          <AgentAvatar accent="var(--agent-teal)" kind="codex" size="l" needsYou label="codex · teal" />
          <AgentAvatar accent="var(--agent-slate)" kind="goose" icon={registryInfo('registry-goose')?.icon} label="goose" />
        </Row>
        <Row><span className="contents" data-ring-samples="">
          {(['working', 'needs-you', 'finished', 'idle', 'unknown'] as const).map((s, i) => (
            <StateRing key={s} shape={s} size="l"><AgentAvatar accent={`var(--agent-${AGENT_COLOUR_NAMES[i] ?? 'slate'})`} kind={KINDS[i] ?? s} size="l" /></StateRing>
          ))}
          <StateRing shape="failed" size="l"><AgentAvatar accent="var(--agent-rose)" kind="codex" size="l" /></StateRing>
          <StateRing shape="working"><AgentAvatar accent="var(--agent-sky)" kind="claude" /></StateRing>
        </span></Row>
      </Section>
      <Section title={t('kit-roles')}>
        <Row>{TEAM_ROLES.map((r) => <RoleBadge key={r} role={r} />)}</Row>
        <Row>
          <RoleBadge role="leader" away="not-running" />
          <RoleBadge role="leader" away="offline" />
          <RoleBadge role="developer" away="not-running" />
        </Row>
        <Row>{TEAM_ROLES.map((r) => <RoleBadge key={r} role={r} compact />)}<RoleBadge role="leader" away="not-running" compact /></Row>
        <Row>
          {([['claude-code', 'amber', 'leader'], ['codex', 'teal', 'developer'], ['gemini', 'violet', 'reviewer']] as const).map(([kind, colour, role]) =>
            <span key={kind} className="inline-flex min-w-0 items-center gap-1.5">
              <AgentAvatar accent={`var(--agent-${colour})`} kind={kind} size="s" />
              <span className="truncate text-sm font-medium text-ink">{`${kind} · ${colour}`}</span>
              <RoleBadge role={role} />
            </span>)}
        </Row>
        {/* t-11062: the leader's crown is on the avatar at the middle and large sizes only, dashed while its run is away; a helper's corner mark. */}
        <Row>
          <AgentAvatar accent="var(--agent-amber)" kind="claude-code" size="s" role={{ role: 'leader' }} />
          <AgentAvatar accent="var(--agent-amber)" kind="claude-code" role={{ role: 'leader' }} />
          <AgentAvatar accent="var(--agent-amber)" kind="claude-code" size="l" role={{ role: 'leader' }} />
          <AgentAvatar accent="var(--agent-amber)" kind="claude-code" size="l" role={{ role: 'leader', away: 'not-running' }} />
          <span className="text-sm text-muted" data-helper-mark=""><Icon name="helper" className="me-0.5 inline size-3 align-[-0.125em] rtl:-scale-x-100" />{t('helper-started-by', { name: 'claude-code · amber' })}</span>
        </Row>
      </Section>
      <Section title={t('kit-cards')}>
        <div className="grid gap-3 sm:grid-cols-3">
          <Card><strong>laptop</strong><span className="text-muted">Linux · 0.3.34</span></Card>
          <Card selected onClick={() => {}}><strong>vps-1</strong><span className="text-muted">Linux · 0.3.34</span></Card>
          <Card density="dense"><KeyValue items={[{ label: t('device-name'), value: 'web-10a3e055', mono: true }, { label: t('device-fingerprint'), value: '91c2 9a46 6de1', mono: true }]} /></Card>
        </div>
        <Card density="flush">
          <div className="grid gap-0.5 p-2">
            <ListRow leading={<AgentAvatar accent="var(--agent-amber)" kind="claude" size="s" />} label="claude · amber" meta={<StatusMark state="needs-you" />} onClick={() => {}} />
            <ListRow current leading={<AgentAvatar accent="var(--agent-teal)" kind="codex" size="s" />} label="codex · teal" meta={<><Tag mono>±6</Tag><StatusMark state="working" /></>} onClick={() => {}} />
            <ListRow leading={<Icon name="folder" className="size-4 text-muted" />} label="login-fix" meta={<StatusMark state="finished" failed />} />
          </div>
          <SettingRow label={t('kit-sample-notify')} hint={t('kit-sample-notify-hint')}>{(l, h) => <Toggle checked={notify} onChange={setNotify} labelledBy={l} describedBy={h} />}</SettingRow>
          <SettingRow label={t('fleet-group-by')}>{(l) => <SegmentedControl labelledBy={l} items={GROUPS.map((g) => ({ value: g, label: t(`fleet-group-${g}`) }))} value={by} onChange={setBy} />}</SettingRow>
          <SettingRow label={t('agent-does-not-ask')} hint={t('agent-does-not-ask-explain')}>{(l, h) => <Toggle risk checked={free} onChange={setFree} labelledBy={l} describedBy={h} />}</SettingRow>
        </Card>
      </Section>
      <Section title={t('kit-controls')}>
        <Row>
          <Groups by={by} onBy={setBy} />
          <FilterField value={query} onChange={setQuery} label={t('filter-placeholder')} placeholder={t('filter-short')} className="w-48" />
          <Toggle checked={false} onChange={() => {}} label={t('kit-sample-notify')} />
          <Toggle checked onChange={() => {}} label={t('kit-sample-notify')} />
          <Toggle risk checked onChange={() => {}} label={t('agent-does-not-ask')} />
          <Toggle checked disabled onChange={() => {}} label={t('kit-sample-notify')} />
          <Tooltip text={t('agent-address-copy')}><button type="button" className="ide-iconbtn" aria-label={t('agent-address-copy')}><Icon name="copy" /></button></Tooltip>
        </Row>
      </Section>
      <Section title={t('kit-counts')}>
        <Row>
          <StatTile value={2} tone="needs" label={t('state-needs-you')} mark={<StatusMark state="needs-you" />} />
          <StatTile value={3} label={t('state-working')} mark={<StatusMark state="working" />} pressed={pressed} onPress={() => setPressed(!pressed)} />
          <StatTile value={0} tone="needs" label={t('state-needs-you')} mark={<StatusMark state="needs-you" />} />
          <StatTile value={1} label={t('fleet-failed')} mark={<StatusMark state="finished" failed />} />
        </Row>
      </Section>
      <Section title={t('kit-notices')}>
        <Callout tone="needs" icon="terminal" title={t('kit-sample-ask', { name: 'codex · teal' })} actions={<><Button size="sm">{t('approval-deny')}</Button><Button size="sm" variant="need">{t('approval-allow')}</Button></>}>
          <code className="font-mono">cargo test -p agora-core</code>
        </Callout>
        <Callout tone="info" icon="machine" title={t('kit-sample-offline')}>{t('kit-sample-offline-line')}</Callout>
        <Callout tone="danger" icon="warn" title={t('approval-failed')} actions={<Button size="sm" variant="ghost">{t('fleet-filter-clear')}</Button>} />
        <Callout tone="success" icon="check" title={t('kit-sample-joined')} />
        {/* F518222: the line over a terminal whose keys may not have arrived. A real one needs a cut link, so it is shown here. */}
        <div className="relative h-40 sm:h-20" data-kit-typing-lost=""><TypingLost gate={lostSample} asking={false} onClosed={() => {}} /></div>
      </Section>
      <Section title={t('kit-empty')}>
        <div className="grid gap-3 sm:grid-cols-2">
          <Card><EmptyState icon="chat" title={t('empty-messages-title')} line={t('empty-messages-hint')} action={<Button variant="primary" size="sm">{t('action-start-agent')}</Button>} /></Card>
          <Card><EmptyState ok icon="check" title={t('empty-changes-title')} line={t('empty-changes-hint')} /></Card>
        </div>
      </Section>
      <Section title={t('kit-copy')}>
        <div className="grid max-w-md gap-2"><CopyChip text="agora hub login" /></div>
      </Section>
      <Section title={t('kit-popover')}><Popovers /></Section>
      <Section title={t('kit-lists')}><ListsAndDetails /></Section>
      <Section title={t('kit-rtl')}>
        <div dir="rtl" className="grid gap-2">
          <Row><Groups by={by} onBy={setBy} /><Toggle checked={notify} onChange={setNotify} label={t('kit-sample-notify')} /><StatusPill state="working" /><AgentAvatar accent="var(--agent-violet)" kind="gemini" needsYou /></Row>
          <Callout tone="needs" icon="terminal" title={t('kit-sample-ask', { name: 'claude · amber' })} actions={<Button size="sm" variant="primary">{t('approval-allow')}</Button>} />
        </div>
      </Section>
    </section>
  );
}
