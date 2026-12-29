// docs/ux/sidebar-projects.md, "Start an agent in a project with one click": the + on a project row, the card that says an agent is
// starting (or why it did not), the note for a machine that is offline, and the start entries of the row's menu. The start is the
// ordinary signed one (ADR-0052) with every default of the start window: Ask before acting (ADR-0059: "Don't ask" is never remembered or
// reused), the machine's own account, no isolated working copy, and the model and effort the start window would preselect for that kind
// on that machine. Whenever something is not clear, the start window opens filled in instead.
import { createContext, useCallback, useContext, useEffect, useRef, useState } from 'react';
import { t } from '../i18n';
import type { MenuItem } from '../layout/Menu';
import type { DirectoryInfo } from '../net/directory';
import { visible } from '../net/hidden';
import { placesOf, plusPlan, rememberProjectStart, useUsualStarts, type PlusPlan, type UsualStart } from '../net/projectStart';
import { foldProjectId } from '../net/projectIds';
import type { SidebarProject } from '../net/sidebarProjects';
import type { MachineModel, ProjectChoice } from '../net/view';
import type { AgentTileModel } from '../model';
import { Icon } from './Icon';
import { AgentAvatar, Button } from './kit';
import { recall } from './launchMemory';
import { chosenSettings } from './launchSettingsModel';
import type { KindChoice } from './StartAgent';
import { kindOrder } from './StartKinds';

/** What a one-click start needs from the window; absent where this window may not start agents (a viewer). */
export interface ProjectStarting {
  machines: readonly MachineModel[];
  known: readonly ProjectChoice[];
  inspect: (node: string, path: string, createIdentity: boolean) => Promise<DirectoryInfo>;
  loadKinds: (node: string) => Promise<KindChoice[]>;
  /** The signed start with the start window's defaults; `undefined` when the window took it over (a sign-in card). */
  launch: (node: string, info: DirectoryInfo, kind: string, settings: [string, string][]) => Promise<{ agentId: string } | { failure: string } | undefined>;
  /** Opens the start window, filled in with what is given. */
  openStart: (at: { node?: string; path?: string; kind?: string }) => void;
}

/** A start on its way from a project row, until its agent shows in the list (or with the reason it did not start). */
export interface PendingStart { node: string; kind: string; agentKey?: string; failure?: string }

const nameOf = (machines: readonly MachineModel[], node: string) => visible(machines.find((m) => m.id === node)?.name ?? node);

/** The one-click starter of the left list: the plan of each row, the starts on their way, and the kinds each machine has. */
export function useProjectStarter(starting: ProjectStarting | undefined, fleet: readonly AgentTileModel[]) {
  const usual = useUsualStarts();
  const [pending, setPending] = useState<ReadonlyMap<string, PendingStart>>(new Map());
  const [kinds, setKinds] = useState<ReadonlyMap<string, KindChoice[] | 'loading' | 'failed'>>(new Map());
  const alive = useRef(true);
  const inFlight = useRef(new Set<string>());
  useEffect(() => {
    alive.current = true;
    const inflight = inFlight.current;
    return () => { alive.current = false; inflight.clear(); };
  }, []);
  const set = (key: string, p: PendingStart | undefined) => setPending((m) => {
    const next = new Map(m);
    if (p) next.set(key, p); else next.delete(key);
    return next;
  });
  // A start whose agent is in the list now has done its work.
  useEffect(() => {
    const ids = new Set(fleet.map((a) => a.id));
    if ([...pending.values()].some((p) => p.agentKey && ids.has(p.agentKey))) {
      setPending((m) => new Map([...m].filter(([, p]) => !p.agentKey || !ids.has(p.agentKey))));
    }
  }, [fleet, pending]);

  const online = useCallback((node: string) => !!starting?.machines.find((m) => m.id === node)?.online, [starting]);
  const placesFor = (row: SidebarProject) => placesOf(row.key, starting?.known ?? [], row.folders, usual.get(foldProjectId(row.key)));
  const planOf = (row: SidebarProject): PlusPlan => plusPlan(placesFor(row), usual.get(foldProjectId(row.key)), online);

  const asked = useRef(new Set<string>());
  // Read while the menu draws its list (during a render), so the load starts after it: no state of this hook changes in a render.
  const kindsOf = (node: string): KindChoice[] | 'loading' | 'failed' => {
    const had = kinds.get(node);
    if (had || !starting || asked.current.has(node)) return had ?? 'loading';
    asked.current.add(node);
    queueMicrotask(() => starting.loadKinds(node).then(
      (k) => { if (alive.current) setKinds((m) => new Map(m).set(node, k)); },
      () => { asked.current.delete(node); if (alive.current) setKinds((m) => new Map(m).set(node, 'failed')); },
    ));
    return 'loading';
  };

  /** Starts `kind` in the row's project on `node` at once, or opens the start window when something there is not clear. */
  const startOn = async (row: SidebarProject, node: string, kind: string, path: string) => {
    // One start at a time per project: a second click while one is on its way does nothing.
    const on = pending.get(row.key);
    if (!starting || inFlight.current.has(row.key) || (on && !on.failure && !on.agentKey)) return;
    inFlight.current.add(row.key);
    try {
      const window = () => { if (!alive.current) return; set(row.key, undefined); starting.openStart({ node, path, kind }); };
      set(row.key, { node, kind });
      let info: DirectoryInfo;
      let choice: KindChoice | undefined;
      try {
        // The folder as the machine finds it now, and the kind as it has it now: a folder gone, another project there, a device it does
        // not trust, or a kind no longer installed opens the start window, which says why.
        info = await starting.inspect(node, path, false);
        if (!alive.current) return;
        if (foldProjectId(info.projectId) !== foldProjectId(row.key)) return window();
        const allKinds = await starting.loadKinds(node);
        if (!alive.current) return;
        choice = allKinds.find((k) => k.kind === kind && k.installed);
      } catch {
        return window();
      }
      if (!choice) return window();
      const specs = choice.settings ?? [];
      const settings = chosenSettings(recall(node, kind, specs), specs);
      let r: Awaited<ReturnType<ProjectStarting['launch']>>;
      try {
        r = await starting.launch(node, info, kind, settings);
      } catch {
        if (alive.current) set(row.key, undefined);
        return;
      }
      if (!alive.current) return;
      if (!r) return set(row.key, undefined);
      if ('failure' in r) return r.failure === 'approval-not-trusted' ? window() : set(row.key, { node, kind, failure: r.failure });
      rememberProjectStart(row.key, { node, kind, path: info.path });
      set(row.key, r.agentId ? { node, kind, agentKey: `${node}/${r.agentId}` } : undefined);
    } finally {
      inFlight.current.delete(row.key);
    }
  };

  /** A kind's name as a machine lists it, or its id while that is not known. */
  const kindName = (node: string, kind: string) => {
    const k = kinds.get(node);
    return (Array.isArray(k) ? k.find((x) => x.kind === kind)?.name : undefined) || kind;
  };

  /** What + does for the row. */
  const plus = (row: SidebarProject) => {
    const plan = planOf(row);
    if (plan.act === 'start') void startOn(row, plan.node, plan.kind, plan.path);
    else if (plan.act === 'window') starting?.openStart({ node: plan.node, path: plan.path });
  };

  return { starting, usual, pending, planOf, placesFor, kindsOf, kindName, startOn, plus, dismiss: (key: string) => set(key, undefined), online };
}
export type ProjectStarter = ReturnType<typeof useProjectStarter>;
/** The window's one starter (App.tsx), shared by the left list, its keys and the command palette; absent where it may not start agents. */
export const ProjectStartContext = createContext<ProjectStarter | undefined>(undefined);
export const useProjectStarterOfWindow = () => useContext(ProjectStartContext);

/** The words of a plan, for the + button's name and tooltip. */
export function planWords(plan: PlusPlan, project: string, machines: readonly MachineModel[], kindName: (node: string, kind: string) => string): string {
  const name = visible(project);
  switch (plan.act) {
    case 'start':
      return plan.instead
        ? t('project-start-instead', { kind: kindName(plan.node, plan.kind), project: name, machine: nameOf(machines, plan.node), usual: nameOf(machines, plan.instead) })
        : t('project-start-usual', { kind: kindName(plan.node, plan.kind), project: name, machine: nameOf(machines, plan.node) });
    case 'window':
      return t('project-start-in', { project: name });
    case 'off':
      return t('project-start-offline', { machine: nameOf(machines, plan.offline) });
  }
}

/** The + on a project row. */
export function ProjectPlus({ row, starter, machines, className }: { row: SidebarProject; starter: ProjectStarter; machines: readonly MachineModel[]; className?: string }) {
  const plan = starter.planOf(row);
  const words = planWords(plan, row.name, machines, starter.kindName);
  const busy = !!starter.pending.get(row.key) && !starter.pending.get(row.key)?.failure;
  return <button type="button" className={className} disabled={plan.act === 'off' || busy} aria-label={words} title={words}
    data-project-plus={plan.act} onClick={() => starter.plus(row)}><Icon name="plus" className="size-3.5" /></button>;
}

/** Under an open project: a start on its way, or why it did not start; and the note for a usual machine that is offline. */
export function ProjectStartNotes({ row, starter, machines }: { row: SidebarProject; starter: ProjectStarter; machines: readonly MachineModel[] }) {
  const p = starter.pending.get(row.key);
  const plan = starter.planOf(row);
  const usual: UsualStart | undefined = starter.usual.get(foldProjectId(row.key));
  const offline = plan.act === 'off' ? plan.offline : plan.act === 'start' && plan.instead ? plan.instead : undefined;
  return <>
    {offline && <div className="flex items-center gap-2 px-2 py-0.5 text-xs text-muted" data-project-offline={offline}>
      <Icon name="machine" className="size-3.5" />
      <span className="min-w-0 flex-1 truncate">{t('project-start-offline', { machine: nameOf(machines, offline) })}</span>
      {plan.act === 'start' && usual && <Button size="sm" disabled={!!p && !p.failure} onClick={() => void starter.startOn(row, plan.node, plan.kind, plan.path)}>
        {t('project-start-use', { machine: nameOf(machines, plan.node) })}</Button>}
    </div>}
    {p && <div role={p.failure ? 'alert' : 'status'} data-project-starting={p.failure ? 'failed' : 'starting'}
      className="ide-row ide-card my-0.5 flex-1 border border-dashed border-line">
      <span className="opacity-60"><AgentAvatar accent="" kind={p.kind} size="s" /></span>
      <span className="flex min-w-0 flex-1 flex-col gap-0.5">
        <span className="truncate">{starter.kindName(p.node, p.kind)}</span>
        <span className={`truncate text-xs ${p.failure ? 'text-danger' : 'text-muted'}`}>{p.failure ? t(p.failure) : `${t('project-start-starting')} · ${nameOf(machines, p.node)}`}</span>
      </span>
      {p.failure && <button type="button" className="ide-iconbtn size-6" aria-label={t('project-start-dismiss')} title={t('project-start-dismiss')} onClick={() => starter.dismiss(row.key)}><Icon name="close" className="size-3.5" /></button>}
    </div>}
  </>;
}

/** The start entries of a project row's menu: one per kind of the machine it would start on (the usual one ticked; one the machine lacks
 * dimmed), the project's machines (each opens its own kinds), and More options…. Read when the menu opens. */
export function startMenuItems(row: SidebarProject, starter: ProjectStarter, machines: readonly MachineModel[]): MenuItem[] {
  const places = starter.placesFor(row);
  const usual = starter.usual.get(foldProjectId(row.key));
  const live = places.filter((p) => starter.online(p.node));
  const place = (usual && live.find((p) => p.node === usual.node)) ?? live[0];
  const kindItems = (at: { node: string; path: string }): MenuItem[] => {
    const kinds = starter.kindsOf(at.node);
    if (kinds === 'loading') return [{ label: t('project-start-kinds-loading'), disabled: true, pending: true }];
    if (kinds === 'failed') return [{ label: t('project-start-kinds-failed'), disabled: true }];
    const order = kindOrder(kinds.filter((k) => k.kind !== 'shell'));
    const items = [...order.installed, ...order.untested, ...order.missing].map((k): MenuItem => {
      const usualHere = usual?.kind === k.kind;
      return {
        label: k.name || k.kind,
        checked: usualHere,
        disabled: !k.installed,
        hint: !k.installed ? t('project-start-not-on', { machine: nameOf(machines, at.node) }) : usualHere ? t('project-start-usual-mark') : undefined,
        run: () => void starter.startOn(row, at.node, k.kind, at.path),
      };
    });
    return items.length ? items : [{ label: t('project-start-no-kinds', { machine: nameOf(machines, at.node) }), disabled: true }];
  };
  const items: MenuItem[] = [{ label: t('project-start-in', { project: visible(row.name) }), disabled: true }];
  if (place) items.push(...kindItems(place));
  else items.push({ label: places[0] ? t('project-start-offline', { machine: nameOf(machines, places[0].node) }) : t('project-start-no-machine'), disabled: true });
  if (places.length > 1) {
    items.push({ label: t('project-start-on'), disabled: true, divider: true });
    for (const p of places) {
      const up = starter.online(p.node);
      items.push({
        label: nameOf(machines, p.node),
        checked: p.node === place?.node,
        disabled: !up,
        hint: up ? undefined : t('project-start-machine-offline'),
        items: up ? [{ label: t('project-start-in-on', { project: visible(row.name), machine: nameOf(machines, p.node) }), disabled: true }, ...kindItems(p)] : undefined,
      });
    }
  }
  items.push({ label: t('project-start-more'), divider: true, run: () => starter.starting?.openStart({ node: place?.node, path: place?.path }) });
  return items;
}
