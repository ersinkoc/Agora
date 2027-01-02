// @vitest-environment jsdom
// F518909: one person's session leaves nothing for the next one in this window's memory. `forgetSession` (net/sessionMemory.ts) forgets
// every module store that holds a person's data or an ask they left open; this test fills each and checks it is empty after it. STORES below
// is the list of every module-level store of `net/` and `components/` with what it is: a new store has to be put in it, and in
// `SESSION_RESETS` when it holds a person's data or an ask they left open.
import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { describe, expect, it, vi } from 'vitest';
import { askAddTask, askOpenTask, setSharedBoardQuery, useAddTaskAsk, usePendingOpenTask, useSharedBoardQuery } from '../components/boardQuery';
import { ALL_TASKS } from '../components/boardChores';
import { rememberAccounts, useAccountLabel } from './accounts';
import { closeAsk } from './closeAgent';
import { copyRefused } from './copyRefused';
import { savedFile } from './desktopSaved';
import { giveAsk, noteRefusal, offersGive } from './give';
import { handOnsNow, startHandOn } from './handingOn';
import { installsNow, startInstall } from './installing';
import { lastReplyAsk } from './lastReply';
import { rememberSent, sentImage } from './sentImages';
import { forgetSession } from './sessionMemory';
import { isSkipCapable, markSkipCapable, recordSkipAnswer, skipAnswerOf } from './skipApproval';
import { noteRoleStart, roleStartRows } from './teamStart';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

/** Every module-level store, by `file:name`: 'forgotten' (by `forgetSession`), or why it is kept over a new session. */
const STORES: Record<string, string> = {
  'components/AnswerButton.tsx:bubble': 'this tab’s UI state',
  'components/AnswerButton.tsx:hide': 'this tab’s UI state',
  'components/AnswerButton.tsx:finger': 'this tab’s UI state',
  'components/AnswerButton.tsx:scrolled': 'this tab’s UI state',
  'components/AnswerButton.tsx:watching': 'this tab’s UI state',
  'components/ApprovalRequest.tsx:KIND_WORDS': 'constant',
  'components/ApprovalRequest.tsx:rootFont': 'this tab’s UI state',
  'components/ApprovalRequest.tsx:rootWatch': 'this tab’s UI state',
  'components/boardQuery.ts:asked': 'forgotten',
  'components/boardQuery.ts:held': 'forgotten',
  'components/boardQuery.ts:openAsked': 'forgotten',
  'components/ColourChoice.tsx:asked': 'forgotten',
  'components/AgentLookChoice.tsx:asked': 'forgotten',
  'components/BoardTaskDetails.tsx:LEADER_LINES': 'constant',
  'components/BoardTaskDetails.tsx:lateEdits': 'kept: era-tagged with draftsCleared (F518905)',
  'components/BoardTaskDetails.tsx:lateId': 'kept: counter',
  'components/cardActivity.tsx:entries': 'this tab’s UI state',
  'components/cardActivity.tsx:timer': 'this tab’s UI state',
  'components/cardLayouts.ts:themed': 'constant',
  'components/cardLayouts.ts:current': 'this browser’s preference',
  'components/ChangesView.tsx:NONE': 'constant',
  'components/ChatEntry.tsx:ON_FILES': 'constant',
  'components/ChatEntry.tsx:VERBS': 'constant',
  'components/chatFocus.ts:focus': 'this tab’s UI state',
  'components/chatMailboxParse.ts:CACHE': 'constant',
  'components/chime.ts:ctx': 'this tab’s UI state',
  'components/CloseAgent.tsx:ownerSubs': 'kept: subscriptions',
  'components/CloseAgent.tsx:restartSent': 'forgotten',
  'components/composerClear.ts:clears': 'this tab’s UI state',
  'components/composerClear.ts:banner': 'this tab’s UI state',
  'components/DeferredMachineJobs.tsx:loading': 'this tab’s UI state',
  'components/DeferredMachineJobs.tsx:ready': 'this tab’s UI state',
  'components/FileManager.tsx:EMPTY_MARKS': 'constant',
  'components/iconSets.ts:asked': 'constant',
  'components/iconSets.ts:loaded': 'constant',
  'components/iconSets.ts:glyphs': 'constant',
  'components/iconSets.ts:want': 'constant',
  'components/MachineJobs.tsx:endedOpen': 'this tab’s UI state: which machines’ ended jobs are unfolded (machine ids)',
  'components/NetworkView.tsx:lastOffers': 'kept: WeakMap by the connection’s update actions: the releases the hub offered last',
  'components/PolishGallery.tsx:quotaGalleryNames': 'constant',
  'components/draftImages.ts:encoded': 'kept: WeakMap keyed by the waiting image bytes, released with the draft',
  'components/sightKeeper.ts:motions': 'kept: WeakMap by the scrolled view: whether it glides, and how far it still has to scroll',
  'components/sightKeeper.ts:waiting': 'kept: WeakMap by the scrolled view, until the next frame',
  'components/PromptBox.tsx:composerDrafts': 'kept: WeakMap by chat source: sources go with the api',
  'components/PromptBox.tsx:drawnBoxes': 'kept: WeakMap by chat source, only the box drawn now; a message is said only while composerDrafts keeps it (draftsCleared guard)',
  'components/PromptBox.tsx:keptLines': 'kept: WeakMap by chat source',
  'components/PromptBox.tsx:leftNotes': 'kept: WeakMap by chat source; said only in the session it came in (draftsCleared guard)',
  'components/PromptBox.tsx:MARKS': 'constant',
  'components/Quota.tsx:wordsRead': 'a cache keyed by the connection’s access, read again for a new one',
  'components/TeamChatMailbox.tsx:bodyTags': 'constant',
  'components/tipOwner.ts:covered': 'this tab’s UI state',
  'components/tipOwner.ts:open': 'this tab’s UI state',
  'components/useAgentRole.ts:made': 'constant',
  'components/useAgentRole.ts:NONE': 'constant',
  'net/agentTasks.ts:indexes': 'kept: WeakMap keyed by the boards list, gone with the view that made it',
  'net/accounts.ts:asked': 'forgotten',
  'net/accounts.ts:labels': 'forgotten',
  'net/accounts.ts:resolver': 'access set and unset by App per connection',
  'net/accounts.ts:version': 'kept: counter',
  'net/accountWords.ts:current': 'this browser’s preference',
  'net/accountWords.ts:extra': 'kept: unknown fields of this browser’s preference, never sent to the hub',
  'net/accountWords.ts:frozen': 'kept: protects a newer storage format',
  'net/accountWords.ts:version': 'kept: counter',
  'net/agentNames.ts:current': 'kept: synced per hub (agentNamesSync)',
  'net/agentLooks.ts:current': 'kept: per-person synced appearance IDs (agentLooksSync)',
  'net/agentLooks.ts:writeIssue': 'this tab’s UI state: the last local appearance write error',
  'net/agentNames.ts:version': 'kept: counter',
  'net/approval.ts:deviceGen': 'kept: approvals: left as it is',
  'net/approval.ts:inFlight': 'kept: approvals: left as it is',
  'net/attention.ts:mode': 'this browser’s preference',
  'net/attention.ts:notify': 'this browser’s preference',
  'net/attention.ts:remind': 'this browser’s preference',
  'net/autoTakeover.ts:current': 'access set and unset by App per connection',
  'net/backCloses.ts:above': 'this tab’s UI state',
  'net/backCloses.ts:following': 'this tab’s UI state',
  'net/backCloses.ts:here': 'this tab’s UI state',
  'net/backCloses.ts:hereSheet': 'this tab’s UI state',
  'net/backCloses.ts:leaving': 'this tab’s UI state',
  'net/backCloses.ts:openSheets': 'this tab’s UI state',
  'net/backCloses.ts:pendingStep': 'this tab’s in-flight Back and the page fragment it may need to restore (at most one second)',
  'net/backCloses.ts:seq': 'this tab’s UI state',
  'net/backCloses.ts:underSheet': 'this tab’s history entry number beneath a sheet',
  'net/clipboardTarget.ts:abouts': 'this tab’s UI state',
  'net/clipboardTarget.ts:known': 'this tab’s UI state',
  'net/clipboardTarget.ts:targets': 'this tab’s UI state',
  'net/clipboardTarget.ts:last': 'this tab’s UI state',
  'net/clipboardTarget.ts:listening': 'this tab’s UI state',
  'net/clipboardTarget.ts:version': 'kept: counter',
  'net/closeAgent.ts:asking': 'forgotten',
  'net/copyRefused.ts:refused': 'forgotten',
  'net/desktopDrop.ts:panes': 'this tab’s UI state',
  'net/desktopNotify.ts:prefs': 'this browser’s preference',
  'net/desktopNotify.ts:support': 'this browser’s preference',
  'net/desktopSaved.ts:last': 'forgotten',
  'net/dismissed.ts:all': 'derived: ids and the synced clearings',
  'net/dismissed.ts:ids': 'this browser’s preference',
  'net/errorText.ts:bundles': 'constant',
  'net/boardEdit.ts:BOARD_CAREFUL': 'constant',
  'net/errorText.ts:AGAIN': 'constant',
  'net/errorText.ts:COMPLETE': 'constant',
  'net/errorText.ts:PROTOCOL_PARAMS': 'constant',
  'net/preview.ts:CLOSE_TOO': 'constant',
  'net/errorText.ts:UNCERTAIN': 'constant',
  'net/finished.ts:unseen': 'kept: NOT cleared ("a reload is a new look")',
  'net/fleetPrefs.ts:current': 'this browser’s preference',
  'net/fleetPrefs.ts:fixed': 'this browser’s preference',
  'net/flowLive.ts:readSteps': 'constant',
  'net/frameColourAt.ts:current': 'kept: synced per hub',
  'net/frameColourAt.ts:owner': 'kept: the window’s sync engine, to stop writes after a change of owner',
  'net/frameColoursSync.ts:lastAsk': 'kept: per hub',
  'net/frameColoursSync.ts:lastHub': 'kept: per hub',
  'net/flowEnds.ts:held': 'this browser’s preference: the ends put off with Later',
  'net/giveRefused.ts:dismissed': 'kept: NOT cleared ("for its life")',
  'net/giveRefused.ts:snapshot': 'kept: NOT cleared ("for its life")',
  'net/give.ts:lacking': 'forgotten',
  'net/give.ts:waiting': 'kept: settled by each give’s answer',
  'net/give.ts:asking': 'forgotten',
  'net/give.ts:knownLacking': 'forgotten',
  'net/give.ts:localWriters': 'forgotten',
  'net/give.ts:version': 'kept: counter',
  'net/handingOn.ts:items': 'forgotten',
  'net/highlight.ts:KNOWN': 'constant',
  'net/historyAsk.ts:asking': 'kept: phone only; it opens the History, or the search, of a chat the person opened themselves',
  'net/hubClock.ts:offset': 'this tab’s UI state',
  'net/hubRelease.ts:access': 'access set and unset by App per connection',
  'net/hubRelease.ts:generation': 'kept: counter',
  'net/hubRelease.ts:recheck': 'kept: timer',
  'net/hubRelease.ts:view': 'kept: set with the access',
  'net/idle.ts:held': 'this browser’s preference',
  'net/idleLine.ts:shown': 'forgotten',
  'net/imageMeta.ts:PNG_KEEP': 'constant',
  'net/imageMeta.ts:WEBP_KEEP': 'constant',
  'net/installing.ts:items': 'forgotten',
  'net/lastReply.ts:asking': 'forgotten',
  'components/WindowNet.tsx:start': 'kept: the drafts this tab had stored, from the start of the first draw to its end, which is before any sign-out; then forgotten',
  'net/lateStyles.ts:lost': 'kept: the stylesheets of this document that did not come (no person data)',
  'net/layout.ts:current': 'this browser’s preference',
  'net/layout.ts:base': 'what this window last read from or wrote to this browser’s preference (F519015)',
  'net/machineHealth.ts:CRITICAL': 'constant',
  'net/onScreen.ts:shown': 'this tab’s UI state',
  'net/onScreen.ts:combined': 'this tab’s UI state',
  'net/openChanges.ts:open': 'kept: the folders of the views on the page; each leaves with its view',
  'net/openChanges.ts:send': 'kept: set with the api, taken away with it',
  'net/minute.ts:minutes': 'kept: clock',
  'net/minute.ts:timer': 'kept: timer, ends with the last line',
  'net/openChanges.ts:timer': 'kept: timer, ends with the last view',
  'net/partFiles.ts:bootstrap': 'kept: the file names this document came with (no person data)',
  'net/partFiles.ts:bootstrapAddress': 'kept: this document’s own address, without its query',
  'net/partFiles.ts:checking': 'kept: one check at a time, ends with it',
  'net/pasteKinds.ts:byNode': 'kept: per machine capability (no person data)',
  'net/pasteKinds.ts:failedAt': 'kept: per machine',
  'net/pasteKinds.ts:reading': 'kept: per machine',
  'net/pasteKinds.ts:version': 'kept: counter',
  'net/pasteRefused.ts:refused': 'this tab’s UI state',
  'net/pinnedOnScreen.ts:counts': 'this tab’s UI state',
  'net/pinnedOnScreen.ts:version': 'this tab’s UI state',
  'net/preloadError.ts:leaving': 'kept: whether this document is going away',
  'net/preloadError.ts:quiet': 'kept: counter',
  'net/preloadError.ts:updated': 'this tab’s UI state',
  'net/projectIds.ts:folds': 'forgotten',
  'net/projectIds.ts:moves': 'constant',
  'net/projectList.ts:EMPTY': 'constant',
  'net/projectList.ts:current': 'kept: synced per hub (projectsSync)',
  'net/projectList.ts:frozen': 'kept: ',
  'net/projectQuota.ts:current': 'access set and unset by App per connection',
  'net/projectStart.ts:EMPTY': 'constant',
  'net/projectStart.ts:cached': 'this browser’s preference',
  'net/projectStart.ts:version': 'kept: counter',
  'net/quotaView.ts:STATES': 'constant',
  'net/quotaView.ts:current': 'access set and unset by App per connection',
  'net/readMarks.ts:marks': 'kept: synced per hub (readMarksSync)',
  'net/registryCatalog.ts:byKind': 'constant',
  'net/clearReloadDrafts.ts:reset': 'the window’s reset function, holding no draft or session of its own',
  'net/reloadDrafts.ts:kept': 'kept: clearReloadDrafts() on Lock, refused sign-in or a different owner + draftsCleared guard (F518903)',
  'net/reloadDrafts.ts:left': 'kept: clearReloadDrafts() on Lock, refused sign-in or a different owner + draftsCleared guard (t-13750, t-13424)',
  'net/reloadDrafts.ts:storedWrites': 'kept: counter',
  'net/reloadDrafts.ts:storedSizesSeen': 'kept: sizes of this tab\u2019s stored draft images, worked out again after each write; clearReloadDrafts() counts as one',
  'net/reloadDrafts.ts:open': 'kept: clearReloadDrafts() on Lock, sign-in or a different owner',
  'net/reloadDrafts.ts:before': 'kept: clearReloadDrafts()',
  'net/reloadDrafts.ts:cleared': 'kept: counter',
  'net/reloadDrafts.ts:adopted': 'kept: whether the stored task drafts are in `kept` by now; clearReloadDrafts() starts it anew',
  'net/reloadDrafts.ts:watching': 'this tab’s UI state',
  'net/chatPictures.ts:held': 'forgotten',
  'net/chatPictures.ts:queue': 'forgotten',
  'net/chatPictures.ts:viewers': 'forgotten',
  'net/chatPictures.ts:running': 'kept: whether a read is under way; one of an earlier session is thrown away when it answers',
  'net/chatPictures.ts:era': 'counter of sessions (forgetPictures raises it)',
  'net/chatPictures.ts:version': 'kept: counter',
  'net/sentImages.ts:held': 'forgotten',
  'net/sentImages.ts:version': 'kept: counter',
  'net/skipApproval.ts:answers': 'forgotten',
  'net/skipApproval.ts:capable': 'forgotten',
  'net/skipApproval.ts:dismissedUnknown': 'kept: NOT cleared',
  'net/skipApproval.ts:version': 'kept: counter',
  'net/sounds.ts:muted': 'this browser’s preference',
  'net/sounds.ts:prefs': 'this browser’s preference',
  'net/standbyGrant.ts:current': 'access set and unset by App per connection',
  'net/startGrant.ts:current': 'access set and unset by App per connection',
  'net/startRefusal.ts:DISK': 'constant',
  'net/teamChatPost.ts:mine': 'kept: cleared with the access (clearMine)',
  'net/teamChatPost.ts:current': 'access set and unset by App per connection',
  'net/teamChatPost.ts:me': 'kept: setMyPersonId on each connection',
  'net/tellOnce.ts:current': 'kept: setTellScope on each connection, and none when the connection ends (App)',
  'net/tellOnce.ts:watching': 'this tab’s UI state',
  'net/tellOnce.ts:activeNow': 'this tab’s UI state: App sets it from the link',
  'net/tellOnce.ts:chances': 'counter',
  'net/teamChatPost.ts:mineVersion': 'kept: counter',
  'net/teamStart.ts:starts': 'forgotten',
  'net/teamStart.ts:version': 'kept: counter',
  'net/time.ts:formatters': 'constant',
  'net/files.ts:FAILURES': 'constant',
  'net/agentLife.ts:timer': 'kept: clock',
  'net/agentLife.ts:now': 'kept: clock',
  'components/ApprovalCard.tsx:FIELD_WORDS': 'constant',
  'net/tool.ts:BARE': 'constant',
  'net/view.ts:AUTO_OFF_WORDS': 'constant',
  'net/view.ts:AUTO_WORDS': 'constant',
  'net/view.ts:EARLY_KINDS': 'constant',
  'net/view.ts:UPDATE_STAGES': 'constant',
  'net/sentImages.ts:era': 'counter of sessions (forgetSent raises it)',
};

/** The module-level stores the sources declare now (a `let`, or a `const` holding a new Map, Set or WeakMap; not the listeners' sets). */
function declared(): string[] {
  const root = join(__dirname, '..');
  const out: string[] = [];
  for (const dir of ['net', 'components']) {
    for (const file of readdirSync(join(root, dir))) {
      if (!/\.tsx?$/.test(file) || /\.test\./.test(file)) continue;
      for (const line of readFileSync(join(root, dir, file), 'utf8').split('\n')) {
        const m = /^(?:export )?(?:let ([A-Za-z_]+)|const ([A-Za-z_]+)(?:: [^=]+)? = new (?:Map|Set|WeakMap))/.exec(line);
        const name = m?.[1] ?? m?.[2];
        if (name && !/listeners$/i.test(name)) out.push(`${dir}/${file}:${name}`);
      }
    }
  }
  return out;
}

describe('a new session in this window (F518909)', () => {
  // What the hook-only stores hold, read the way the window reads them.
  function read(): Record<string, unknown> {
    const out: Record<string, unknown> = {};
    function Probe() {
      out.label = useAccountLabel('n1', 'codex', 'acc-1');
      out.query = useSharedBoardQuery('board-p')?.query;
      out.addTask = !!useAddTaskAsk('board-p');
      out.openTask = usePendingOpenTask()?.task;
      return null;
    }
    const host = document.createElement('div');
    const root = createRoot(host);
    act(() => root.render(<Probe />));
    act(() => root.unmount());
    return {
      ...out,
      installs: installsNow().length, handOns: handOnsNow().length, give: !!giveAsk.get(), close: !!closeAsk.get(), lastReply: lastReplyAsk.get(),
      copy: copyRefused.get(), saved: savedFile.get()?.name, skipCapable: isSkipCapable('n1'), skipAnswer: skipAnswerOf('n1/r1'),
      giveOffered: offersGive('n1'), thumb: sentImage('0a0b')?.name,
      roleStarts: roleStartRows({ projectId: 'p' }, [], new Set(), new Set(), 1).length,
    };
  }

  it('forgets what the session before held and the asks it left open', () => {
    startInstall({ node: 'n1', installId: 'i1', name: 'Claude Code', startedMs: 1 });
    startHandOn({ key: 'h1', task: 'Secret plan', machine: 'Box', projectId: 'p', startedMs: 1 });
    giveAsk.ask({ key: 'p/t-9', projectId: 'p', taskId: 't-9', project: 'Release', title: 'Secret plan' });
    closeAsk.ask('n1/a1', 'row');
    lastReplyAsk.ask('n1/a1');
    copyRefused.show('ghp_secret');
    savedFile.show({ name: 'secret.txt', folder: '/home/a', ok: true });
    markSkipCapable('n1');
    recordSkipAnswer('n1/r1', { approved: true, agent: 'n1/a1', option: 'mode', value: 'yolo' });
    noteRefusal('n1', 'protocol.capability_missing');
    rememberAccounts('n1', [{ id: 'acc-1', label: 'work@example' } as never]);
    rememberSent(new Uint8Array([10, 11]), { name: 'screenshot.png' });
    noteRoleStart('n1/a1', { projectId: 'p' }, 'developer' as never, 0);
    setSharedBoardQuery('board-p', { ...ALL_TASKS, text: 'secret' } as never);
    askAddTask('board-p', document.createElement('button'));
    askOpenTask('board-p', 't-9');
    expect(read()).toEqual({ label: 'work@example', query: { ...ALL_TASKS, text: 'secret' }, addTask: true, openTask: 't-9', installs: 1, handOns: 1,
      give: true, close: true, lastReply: 'n1/a1', copy: 'ghp_secret', saved: 'secret.txt', skipCapable: true, skipAnswer: 'approved',
      giveOffered: false, thumb: 'screenshot.png', roleStarts: 1 });
    forgetSession('end');
    expect(read()).toEqual({ label: undefined, query: ALL_TASKS, addTask: false, openTask: undefined, installs: 0, handOns: 0, give: false,
      close: false, lastReply: undefined, copy: undefined, saved: undefined, skipCapable: false, skipAnswer: undefined, giveOffered: true,
      thumb: undefined, roleStarts: 0 });
  });

  it('forgets at the next start only what can arrive late, never an ask made as the window opens', () => {
    giveAsk.ask({ key: 'p/t-1', projectId: 'p', taskId: 't-1', project: 'Release', title: 'Mine' });
    askOpenTask('board-p', 't-1');
    startHandOn({ key: 'h2', task: 'Late', machine: 'Box', projectId: 'p', startedMs: 1 });
    forgetSession('start');
    expect([!!giveAsk.get(), handOnsNow().length]).toEqual([true, 0]);
    forgetSession('end');
    expect(!!giveAsk.get()).toBe(false);
  });

  it('runs every reset even when one throws', () => {
    const after = vi.fn();
    forgetSession('end', [{ reset: () => { throw new Error('broken store'); }, late: true }, { reset: after, late: true }]);
    expect(after).toHaveBeenCalledOnce();
  });

  it('keeps nothing from an upload that ends after a new session began', () => {
    forgetSession('end');
    const before = 0;
    forgetSession('start');
    rememberSent(new Uint8Array([12]), { name: 'late.png' }, before);
    expect(sentImage('0c')).toBeUndefined();
  });

  it('knows every module store of net/ and components/, and why each is kept or forgotten', () => {
    const now = declared();
    const unknown = now.filter((k) => !(k in STORES));
    expect(unknown, `new module stores (file:name) not in STORES: ${unknown.join(', ')}. Add each with what it holds, and to SESSION_RESETS in net/sessionMemory.ts when it holds a person's data or an ask they left open`).toEqual([]);
    const gone = Object.keys(STORES).filter((k) => !now.includes(k));
    expect(gone, `stores in STORES no longer in their file: ${gone.join(', ')}. Take them out of STORES`).toEqual([]);
  }, 30_000); // Reading source files takes 0.04–0.2 s on WHITE normally, but can exceed 5 s under disk load.
});
