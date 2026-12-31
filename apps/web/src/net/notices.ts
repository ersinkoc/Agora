// ADR-0130 Amendment A: accepted-task notices in a project's channel, kept by the hub as rows and read in bounded pages. The event stream
// carries only a content-free hint per project (`ProjectNoticesChanged`, folded into `View.noticeHints`); the window reads the project's
// rows again when it connects and after each hint. Scoped members read the shared boards in their snapshot. The owner chooses each
// channel. A refusal stops reads until the next connection, so an older hub gets at most one denied request per connection.
import { useEffect, useRef, useState } from 'react';
import type { agora } from '../gen/agora.js';
import { foldProjectId, sameProject } from '../terminal/typingGrant';
import { CommandError, type CommandBody } from './live';
import type { BoardModel, View } from './view';
import { num } from './view';

type Command = (node: string, body: CommandBody) => Promise<agora.v1.CommandOk.$Properties>;

/** One accepted task as the channel shows it. No dispatcher or reviewer identity (decision 1). */
export interface ProjectNoticeModel { id: string; projectId: string; taskId: string; revision: number; acceptedMs: number; channel: string; createdMs: number }

/** The settings as the hub says them: `inactiveReason` is `review_off`, `not_shared`, or a reason a newer hub may add. */
export interface NoticeSettings { dispatcher: boolean; channel: string; active: boolean; inactiveReason: string }

/** Rows per page (the hub's most) and pages per read: the hub keeps 50 per project channel, so a few pages cover a changed channel too. */
export const NOTICE_PAGE = 50;
export const NOTICE_PAGES = 4;

/** Whether an error is the hub's answer (refused, unknown command) rather than the link going away; only an answer stops asking. */
export const isRefusal = (e: unknown): boolean => e instanceof CommandError && e.code !== 'node.offline';

function noticeOf(n: agora.v1.ProjectNotice.$Properties): ProjectNoticeModel {
  return { id: n.noticeId ?? '', projectId: n.projectId ?? '', taskId: n.taskId ?? '', revision: num(n.reportRevision), acceptedMs: num(n.acceptedMs), channel: n.channel ?? '', createdMs: num(n.createdMs) };
}

/** A project's notices from the start, following `more` for at most `NOTICE_PAGES` pages (oldest first, as the hub pages them). */
export async function readNotices(command: Command, projectId: string): Promise<ProjectNoticeModel[]> {
  const rows: ProjectNoticeModel[] = [];
  let afterCreatedMs = 0;
  let afterNoticeId = '';
  for (let page = 0; page < NOTICE_PAGES; page++) {
    const r = await command('', { projectNoticesPage: { projectId, afterCreatedMs, afterNoticeId, limit: NOTICE_PAGE } });
    const got = (r.projectNoticesPage?.notices ?? []).map(noticeOf).filter((n) => sameProject(n.projectId, projectId) && n.id);
    rows.push(...got);
    const last = got[got.length - 1];
    if (!r.projectNoticesPage?.more || !last) break;
    afterCreatedMs = last.createdMs;
    afterNoticeId = last.id;
  }
  return rows;
}

export async function readNoticeSettings(command: Command, projectId: string): Promise<NoticeSettings> {
  const r = await command('', { projectNoticesSettingsGet: { projectId } });
  const s = r.projectNoticesSettings;
  if (!s) throw new CommandError('protocol.invalid_message');
  return { dispatcher: !!s.dispatcher, channel: s.channel ?? '', active: !!s.active, inactiveReason: s.inactiveReason ?? '' };
}

/** Saves the channel (empty turns channel notices off) and whether the person who gave a task hears it was accepted (ADR-0130 Amendment B;
 *  as read unless given). The hub answers the new settings. */
export async function saveNoticeChannel(command: Command, projectId: string, read: NoticeSettings, channel: string, dispatcher = read.dispatcher): Promise<NoticeSettings> {
  const r = await command('', { projectNoticesSettingsSet: { projectId, dispatcher, channel } });
  const s = r.projectNoticesSettings;
  if (!s) return readNoticeSettings(command, projectId);
  return { dispatcher: !!s.dispatcher, channel: s.channel ?? '', active: !!s.active, inactiveReason: s.inactiveReason ?? '' };
}

/** What the reads depend on: the Review-enabled projects and each one's last hint, as one stable string. */
export function noticeReads(v: View | undefined): [string, number][] {
  if (!v) return [];
  return [...v.reviewProjects].sort().map((p) => [p, v.noticeHints?.get(p) ?? 0]);
}

/**
 * The notices of every visible Review-enabled project. `connected` is the live link: each time it comes back every project is read
 * again (the snapshot carries no notices). A hint re-reads that project from the start and replaces its rows, so the hub's expiry and
 * eviction show here too. Projects are read one at a time; a project's older answer never replaces a newer one.
 */
export function useProjectNotices(command: Command | undefined, view: View | undefined, canRead: boolean, connected: boolean): ProjectNoticeModel[] {
  const [rows, setRows] = useState<ReadonlyMap<string, ProjectNoticeModel[]>>(new Map());
  const read = useRef(new Map<string, number>()); // project -> the hint position its last read started at
  const generation = useRef(new Map<string, number>());
  const nextGeneration = useRef(0);
  const connGen = useRef(0);
  const silenced = useRef(false);
  const queue = useRef<Promise<void>>(Promise.resolve());
  const asks = !!command && canRead && connected;
  const wanted = noticeReads(view);
  const wantedSet = new Set(wanted.map(([p]) => p));
  const key = wanted.map(([p, h]) => `${p}\u0000${h}`).join('\n');
  useEffect(() => {
    // A new connection (or a lost one, or another role) starts again.
    connGen.current++;
    read.current.clear();
    generation.current.clear();
    silenced.current = false;
    if (!asks) setRows(new Map());
    return () => { connGen.current++; };
  }, [asks, command]);
  useEffect(() => {
    if (!asks || !command) return;
    const cg = connGen.current;
    for (const project of generation.current.keys()) {
      if (wantedSet.has(project)) continue;
      read.current.delete(project);
      generation.current.delete(project);
    }
    setRows((m) => {
      if ([...m.keys()].every((k) => wantedSet.has(k))) return m;
      const next = new Map<string, ProjectNoticeModel[]>();
      for (const [k, v] of m) if (wantedSet.has(k)) next.set(k, v);
      return next;
    });
    for (const [project, hint] of wanted) {
      if (read.current.get(project) === hint) continue;
      read.current.set(project, hint);
      const gen = ++nextGeneration.current;
      generation.current.set(project, gen);
      queue.current = queue.current.then(async () => {
        if (silenced.current || connGen.current !== cg || generation.current.get(project) !== gen) return;
        try {
          const got = await readNotices(command, project);
          if (connGen.current !== cg || generation.current.get(project) !== gen) return;
          setRows((m) => new Map(m).set(project, got));
        } catch (e) {
          if (connGen.current !== cg || generation.current.get(project) !== gen) return;
          if (isRefusal(e)) {
            silenced.current = true;
            setRows((m) => {
              if (!m.has(project)) return m;
              const next = new Map(m);
              next.delete(project);
              return next;
            });
          } else if (read.current.get(project) === hint) read.current.delete(project); // the link went away: read again when it is back
        }
      });
    }
  }, [asks, command, key]); // eslint-disable-line react-hooks/exhaustive-deps
  return asks ? [...rows].flatMap(([project, notices]) => wantedSet.has(project) ? notices : []) : [];
}

/** A notice as a Team chat row: the board's task title (untrusted, shown as plain text by the row) and the project's name. `personal`: a
 *  task this person gave (ADR-0130 Amendment B), which has no channel; `byLeader`: their leader gave it under their permission (t-6239);
 *  `flow`: a flow's message to this person (ADR-0169 Amendment B), its flow's name and text from the owner's statement (untrusted). */
export interface NoticeRowModel {
  id: string; channel: string; title?: string; project: string; atMs: number; personal?: true; byLeader?: true;
  flow?: { name: string; text: string };
}

// ---- ADR-0130 Amendment B: this person's own notices (tasks they gave that were accepted) ----------------------------------------------

/** One accepted task this person gave, or their leader gave under their permission (`byLeader`, t-6239). No reviewer identity. */
export interface PersonalNoticeModel {
  id: string; projectId: string; taskId: string; revision: number; acceptedMs: number; createdMs: number; byLeader?: true;
}

/** ADR-0169 Amendment B: a flow's message to this person, its text from the step of the statement the owner signed. */
export interface FlowNoticeModel { id: string; projectId: string; taskId: string; flowName: string; text: string; createdMs: number }

/** This person's own lists: accepted tasks they gave, and flows' messages to them. */
export interface PersonalLists { notices: PersonalNoticeModel[]; flows: FlowNoticeModel[] }

const NO_LISTS: PersonalLists = { notices: [], flows: [] };

function flowOf(n: agora.v1.FlowPersonNotice.$Properties): FlowNoticeModel {
  return {
    id: n.noticeId ?? '', projectId: n.projectId ?? '', taskId: n.taskId ?? '', flowName: n.flowName ?? '', text: n.text ?? '',
    createdMs: num(n.createdMs),
  };
}

function personalOf(n: agora.v1.PersonalNotice.$Properties): PersonalNoticeModel {
  return {
    id: n.noticeId ?? '', projectId: n.projectId ?? '', taskId: n.taskId ?? '', revision: num(n.reportRevision), acceptedMs: num(n.acceptedMs),
    createdMs: num(n.createdMs), ...(n.byLeader === true ? { byLeader: true as const } : {}),
  };
}

/** This person's notices and flow messages from the start, following `more` for at most `NOTICE_PAGES` pages. The cursor runs over
 *  both lists in one order (created, then id), so the next page starts after the later of each list's last row. */
export async function readPersonalNotices(command: Command): Promise<PersonalLists> {
  const lists: PersonalLists = { notices: [], flows: [] };
  let afterCreatedMs = 0;
  let afterNoticeId = '';
  for (let page = 0; page < NOTICE_PAGES; page++) {
    const r = await command('', { personalNoticesPage: { afterCreatedMs, afterNoticeId, limit: NOTICE_PAGE } });
    const got = (r.personalNoticesPage?.notices ?? []).map(personalOf).filter((n) => n.id && n.projectId);
    const flows = (r.personalNoticesPage?.flowMessages ?? []).map(flowOf).filter((n) => n.id && n.projectId);
    lists.notices.push(...got);
    lists.flows.push(...flows);
    const last = [got[got.length - 1], flows[flows.length - 1]]
      .filter((n): n is PersonalNoticeModel | FlowNoticeModel => !!n)
      .reduce<{ createdMs: number; id: string } | undefined>(
        (a, n) => !a || n.createdMs > a.createdMs || (n.createdMs === a.createdMs && n.id > a.id) ? n : a, undefined);
    if (!r.personalNoticesPage?.more || !last) break;
    afterCreatedMs = last.createdMs;
    afterNoticeId = last.id;
  }
  return lists;
}

/**
 * This person's own notices, for every role: read when the live link comes back (the snapshot carries none) and after each hint the hub
 * hands this person's windows (`View.personalHint`); each read replaces the rows, so the hub's expiry, eviction and access checks show
 * here too. A refusal (a hub that predates them) stops asking until the next connection; an older answer never replaces a newer one.
 */
export function usePersonalNotices(command: Command | undefined, view: View | undefined, connected: boolean): PersonalLists {
  const [rows, setRows] = useState<PersonalLists>(NO_LISTS);
  const gen = useRef(0);
  const silenced = useRef(false);
  const asks = !!command && connected;
  const hint = view?.personalHint ?? 0;
  useEffect(() => {
    silenced.current = false;
    if (!asks) setRows(NO_LISTS);
  }, [asks, command]);
  useEffect(() => {
    if (!asks || !command || silenced.current) return;
    const mine = ++gen.current;
    readPersonalNotices(command).then(
      (got) => { if (gen.current === mine) setRows(got); },
      (e) => { if (gen.current === mine && isRefusal(e)) silenced.current = true; },
    );
    return () => { gen.current++; };
  }, [asks, command, hint]);
  return asks ? rows : NO_LISTS;
}

// ADR-0130: both kinds of acceptance come from the shared board. A machine's own board can reuse the task number.
function acceptanceBoards(boards: readonly BoardModel[]) {
  return new Map(boards.filter((b) => !b.writer).map((b) => [foldProjectId(b.projectId), b]));
}

/** The newest `limit` personal notices as Team chat rows, with titles from the boards (a task the window cannot see has none). */
export function personalRows(notices: readonly PersonalNoticeModel[], boards: readonly BoardModel[], limit = 5): NoticeRowModel[] {
  const byProject = acceptanceBoards(boards);
  return [...notices]
    .sort((a, b) => b.acceptedMs - a.acceptedMs || b.createdMs - a.createdMs || (a.id < b.id ? 1 : a.id > b.id ? -1 : 0))
    .slice(0, limit)
    .map((n) => {
      const board = byProject.get(foldProjectId(n.projectId));
      const title = board?.tasks.find((t) => t.taskId === n.taskId)?.title;
      return {
        id: `personal-${n.id}`, channel: '', project: board?.project ?? n.projectId, atMs: n.acceptedMs, personal: true as const,
        ...(n.byLeader ? { byLeader: true as const } : {}), ...(title ? { title } : {}),
      };
    });
}

/** ADR-0169 Amendment B: the newest `limit` flow messages to this person as Team chat rows, with the task's title from the boards. */
export function flowRows(flows: readonly FlowNoticeModel[], boards: readonly BoardModel[], limit = 5): NoticeRowModel[] {
  const byProject = new Map<string, BoardModel[]>();
  for (const b of boards) byProject.set(foldProjectId(b.projectId), [...(byProject.get(foldProjectId(b.projectId)) ?? []), b]);
  return [...flows]
    .sort((a, b) => b.createdMs - a.createdMs || (a.id < b.id ? 1 : a.id > b.id ? -1 : 0))
    .slice(0, limit)
    .map((n) => {
      const own = byProject.get(foldProjectId(n.projectId)) ?? [], board = own[0];
      // The message does not say which board's flow wrote it: a number that two boards of the project have names no card.
      const cards = own.flatMap((b) => b.tasks.filter((t) => t.taskId === n.taskId));
      const title = cards.length === 1 ? cards[0]?.title : undefined;
      return {
        id: `flow-${n.id}`, channel: '', project: board?.project ?? n.projectId, atMs: n.createdMs, flow: { name: n.flowName, text: n.text },
        ...(title ? { title } : {}),
      };
    });
}

/** The newest `limit` notices, with titles from the boards; a task the window has not seen yet has none (the row says so). */
export function noticeRows(notices: readonly ProjectNoticeModel[], boards: readonly BoardModel[], limit = 5): NoticeRowModel[] {
  const byProject = acceptanceBoards(boards);
  return [...notices]
    .sort((a, b) => b.acceptedMs - a.acceptedMs || b.createdMs - a.createdMs || (a.id < b.id ? 1 : a.id > b.id ? -1 : 0))
    .slice(0, limit)
    .map((n) => {
      const board = byProject.get(foldProjectId(n.projectId));
      const title = board?.tasks.find((t) => t.taskId === n.taskId)?.title;
      return { id: n.id, channel: n.channel, project: board?.project ?? n.projectId, atMs: n.acceptedMs, ...(title ? { title } : {}) };
    });
}
