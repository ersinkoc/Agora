import { createPortal } from 'react-dom';
import { ChatHead } from './AgentHeader';
import { NoticeWords } from './NoticeWords';
import { PhoneNoticeSpace } from './phoneNoticeContext';
import { registerClipboardTarget } from '../net/clipboardTarget';
import { useMovesCards } from './useAnswerGuard';
import { useCallback, useContext, useEffect, useId, useLayoutEffect, useMemo, useRef, useState, useSyncExternalStore, type DragEvent as ReactDragEvent, type ReactNode } from 'react';
import { t } from '../i18n';
import { visible } from '../net/hidden';
import { machineKey, type AgentTileModel, type CommandModel, type SessionModel } from '../model';
import { isRich, mergeLines, queuedNote, queueState, rejoin, startsConversation, trimLines, type ChatLine, type ChatSource } from '../net/chat';
import { groupTurns, pairDiffs, turnMs, workLines, type TurnItem } from '../net/chatView';
import { atBottom, grew, jumped, keepPosition, laidOut, resized, scrolled, sizeOf, start, type Follow, type Size } from '../net/follow';
import { refusalKey, type ActionResult } from '../net/refusal';
import { applyCommand, filterCommands, slashQuery, stepIndex, uniqueCommands } from '../net/slash';
import { endedGroups, flagOf, transcript, windowed } from '../net/transcript';
import { EmptyChat, FilesChanged, Item, PlanStrip, Turn, WorkingLine } from './ChatEntry';
import { bringInto } from './bringInto';
import { ChatSearch, type RevealLine } from './ChatSearch';
import { shownFor } from '../net/chatFind';
import { QuestionBars, QuestionList, useQuestions, useRailRoom } from './ChatQuestions';
import { questionsAsk, searchAsk } from '../net/historyAsk';
import { ChatStartCards } from './ChatStartCards';
import { CloseAgentContext } from './CloseAgent';
import { closeAsk, isCloseCommand } from '../net/closeAgent';
import { ChatActionsContext, MAX_QUEUED_PROMPT_BYTES, PROMPT_OUTCOME, turnStopWords, promptFailure, utf8Bytes, type PromptFailure, type PromptResult, type PromptSend } from './chatActions';
import { refusalSentence } from '../net/errorText';
import { leftTyped } from '../readyAgent/instruction';
import { IME_GRACE_MS, sendsOnEnter } from './composer';
import { applyFile } from '../net/atFile';
import { FileMenu, NoFiles, useAtFiles } from './composerFiles';
import { useComposerClear } from './composerClear';
import { Icon } from './Icon';
import { onButtonRemoval } from './conversationFocus';
import { PinnedShort, SHORT_PANE_PX, useBelow } from './ApprovalRequest';
import { NoAskBadge } from './NoAskBadge';
import { AsksLessChip } from './AllowAlways';
import { ConversationHistory, historyEmpty } from './ConversationHistory';
import { DroppedPrompt, droppedWords, withWordsBack } from './DroppedPrompt';
import { AgentQuotaButton } from './Quota';
import { SessionBar } from './SessionBar';
import { shownState } from './StateBadge';
import { actsFreely, type OptionKind } from './sessionChoice';
import { ATTENTION_DWELL_MS } from '../net/attention';
import { drafts } from '../plugins/drafts';
import { draftImages, readDraftImages } from './draftImages';
import { DRAFT_IMAGE_BYTES, draftBusy, draftMoved, draftsCleared, keepLeftDraft, registerReloadDraft, takeReloadDraft } from '../net/reloadDrafts';
import { newRequestKey } from '../net/requestKey';
import { PluginMark } from '../plugins/PluginMark';
import { EarlierChat } from './EarlierChat';
import { useLinkHint } from './LinkHint';
import { DROP_NOTE_MS, dropNoteKey, registerDropPane, type DropNote, type DropRefusal } from '../net/desktopDrop';
import { isolated } from './pairChoice';
import { ComposerImagesContext } from '../terminal/paneImages';
import { PictureSourceContext } from './ChatImages';
import { COMPOSER_MAX_IMAGES, composerNoteWords, useComposerImages, type ComposerImage } from './composerImages';
import { ComposerImageRow } from './ComposerImageRow';
import { onFontsLoaded } from '../design/fontsLoaded';
import { Menu, type MenuItem } from '../layout/Menu';
import { LOADING_SHAPE_AFTER_MS } from '../shell/LoadingShape';

// What the header shows for an agent that reported no session (no modes, models or context): state, time and tokens only.
const NO_SESSION: SessionModel = { modes: [], models: [], currentMode: '', currentModel: '', contextTokens: 0, contextWindow: 0 };

// Notices that only mark where the conversation goes on (ADR-0089 decision 5): a divider, never drawn as something that went wrong
// (mac/agent-40, t-937: the resumed mark showed as a red error).
const MARKS: ReadonlySet<string> = new Set(['agent.resumed', 'agent.started_again']);
export const isMark = (line: ChatLine): boolean => line.code !== undefined && MARKS.has(line.code);

// A notice (ADR-0058): something went wrong or changed in the conversation, said by the window from the code the adapter sent.
const notice = (line: ChatLine) => isMark(line) ? (
  <div role="note" data-notice="mark" className="flex max-w-3xl items-center gap-3 py-1 text-[0.8125rem] text-muted">
    <span aria-hidden="true" className="h-px flex-1 bg-line" /><span className="min-w-0 break-words"><NoticeWords line={line} /></span><span aria-hidden="true" className="h-px flex-1 bg-line" />
  </div>
) : (
  <div role="note" className="flex max-w-3xl items-start gap-2 rounded-m border border-danger/60 bg-surface-1 px-3 py-2 text-[0.8125rem] break-words whitespace-pre-wrap text-ink">
    <Icon name="warn" className="mt-0.5 size-3.5 flex-none text-danger" /><span className="min-w-0"><span className="sr-only">{t('chat-error-label')}: </span><NoticeWords line={line} /></span>
  </div>
);

// How many items of a long history are drawn at once, and how many more "Show earlier" adds. The node keeps at most 500 entries, which
// a window draws in full only when asked; the rest of the time a conversation is as light as its newest page.
const PAGE = 120;
/** #908: how long the agent must be out of its turn before a call that never said it finished is drawn stopped: longer than the node's
 *  150 ms coalescing of a call's updates and the skew between the state and the conversation streams. */
export const STOP_GRACE_MS = 1000;
/** After an acknowledged stop, allow a retry if the turn's end never reaches this window (the node's cancel grace is five seconds). */
export const STOP_FEEDBACK_MS = 8000;
// t-11614: below this width of the composer (a phone) its settings are one chip (SessionBar `compact`).
const COMPOSER_NARROW_PX = 380;
// t-16001: the box is the large one by itself once its text takes more rows than this.
const COMPOSER_ROWS = 8;
// "Sent." is said for this long and then goes (no animation, so nothing to reduce); "Queued" stays while the queue strip shows it (its
// own rule, `queuedNote`), and a failure until the next send.
export const SENT_NOTE_MS = 4000;
// The composer's round Send / Stop turn button: 32 px, 44 px on a touch screen.
const ROUND = 'grid size-8 flex-none place-items-center rounded-full transition-[filter,opacity] motion-reduce:transition-none pointer-coarse:size-11';

/** t-13964: how long an ended agent's conversation is waited for before the chat says it could not be read. */
const ENDED_READ_MS = 10000;
// A chat agent has no terminal: you talk to it with requests and read its answers, as a conversation the node keeps (ADR-0038).
// `approvals`: what this agent waits on, pinned above the composer (the caller draws them). `onReview`: the way into the review screen.
// Without `send` (a viewer's window, ADR-0106: the hub would refuse a request) the composer is read-only: the conversation and the agent's
// settings (their menus off without `choose`), and a line that says why there is nothing to type in.
/** t-5500: the last conversation each source gave the window, so a pane drawn again offline shows it. Sources are one per agent and
 *  live as long as the window's connection (App.tsx `chats`), so this holds nothing past them. */
const keptLines = new WeakMap<ChatSource, { lines: ChatLine[]; trimmed: number }>();

// Switching back to the terminal, opening another agent or the window crossing the phone width (t-11898: the conversation is drawn
// again there) unmounts the composer. Only keep a person's unsent draft, its words and its waiting images, in this connection, never a
// prepared plugin message or a submission in flight (one that then does not go is kept after all, see `go`; F518901: what the box got after
// it, words and images, is kept, and a message that then does not go comes back before it).
interface ComposerDraft { agent: string; text: string; images: readonly ComposerImage[]; asked?: Asked; missingImages?: boolean }
const composerDrafts = new WeakMap<ChatSource, ComposerDraft & { generation: number }>();
function remembered(source: ChatSource) {
  const draft = composerDrafts.get(source);
  return draft?.generation === draftsCleared() ? draft : undefined;
}

/** Whether this connection keeps unsent words or images for the agent, whose composer is not drawn now (t-17828). */
export const keepsDraft = (source: ChatSource, agent: string): boolean => remembered(source)?.agent === agent;

function sameDraft(mine: Asked | undefined, text: string, images: readonly ComposerImage[]) {
  return mine && mine.body === text.trim() && mine.images.length === images.length &&
    mine.images.every((im, i) => im === images[i]) ? mine : undefined;
}

function rememberComposer(source: ChatSource, draft: ComposerDraft, generation: number) {
  if (generation !== draftsCleared()) return;
  const kept = { ...draft, generation };
  composerDrafts.set(source, kept);
  // t-13750, t-13424: the draft of a chat left outlives a reload too, words and waiting images (net/reloadDrafts.ts keepLeftDraft).
  // Images that could never fit the allowance are not held here at all: at most ten chats keep at most DRAFT_IMAGE_BYTES each.
  const fits = draft.images.slice(0, COMPOSER_MAX_IMAGES);
  const imageBytes = fits.reduce((n, image) => n + image.bytes.length, 0);
  const holds = imageBytes > 0 && imageBytes <= DRAFT_IMAGE_BYTES;
  const images = holds ? fits : [];
  keepLeftDraft(`prompt:${draft.agent}`, {
    text: draft.text, key: holds || !imageBytes ? sameDraft(draft.asked, draft.text, draft.images)?.key : undefined,
    missingImages: draft.missingImages || fits.length < draft.images.length || (imageBytes > 0 && !holds) || undefined, imagesTooLarge: (imageBytes > 0 && !holds) || undefined,
    imageBytes: holds ? imageBytes : 0, images: holds ? (budget) => draftImages(images, budget) : undefined,
  });
}

/** Whether `text` begins with `words`, as words: "fixture" does not begin with "fix" (t-17861). */
const beginsWith = (text: string, words: string): boolean => text.startsWith(words) && !/^[\p{L}\p{N}]/u.test(text.slice(words.length));

/** A message that did not go and what the person wrote later, as one draft: the message first, never in place of the later words, and once
 *  where they begin with it already. */
function withLater(message: ComposerDraft, later: ComposerDraft): ComposerDraft {
  if (!later.text.trim() && later.images.length === 0) return { ...message, missingImages: message.missingImages || later.missingImages };
  const body = message.text.trim();
  const text = !later.text.trim() ? message.text : !body || beginsWith(later.text.trimStart(), body) ? later.text : `${body}\n\n${later.text}`;
  return { agent: later.agent, text, images: [...message.images, ...later.images.filter((i) => !message.images.includes(i))], missingImages: message.missingImages || later.missingImages };
}

/** t-17861: the box drawn now for a source, which says a message that was sent on an earlier visit and did not go. */
/** `typed`: it stands in the agent's own input box, so nothing is given back here and nothing is offered to be sent again. */
interface Returned { why: PromptFailure | 'typed'; refused?: PromptResult; words: string }
const drawnBoxes = new WeakMap<ChatSource, { agent: string; say: (returned: Returned) => void }>();
/** A `typed` note whose person was not in the chat at the answer: said once, when they come back to it. */
const leftNotes = new WeakMap<ChatSource, { agent: string; note: Returned; generation: number }>();

/** agent-305: a cleanup that keeps nothing forgets what an earlier one kept for this chat. The cleanup also runs while the composer stays
 *  (its source changed): a draft kept then, and the box sent and left empty afterwards, would come back as a draft after a reload. */
function forgetLeft(agent: string, generation: number) {
  if (generation === draftsCleared()) keepLeftDraft(`prompt:${agent}`);
}

/** F518530: a message that was sent and never answered, with the key it went under. The very same draft goes again under that key, so an
 *  agent that did get it does not get it twice; a changed one is a message of its own. */
interface Asked { body: string; images: readonly ComposerImage[]; key: string }

const went = (r: boolean | PromptResult): boolean => (typeof r === 'boolean' ? r : r.ok);

export function PromptBox({ agent, send, source, choose, approvals, onReview, stale, machineAway = false, usage = true, bar = true }: { agent: AgentTileModel; send?: PromptSend; source?: ChatSource; choose?: (agentKey: string, kind: OptionKind, id: string) => Promise<ActionResult>; approvals?: ReactNode; onReview?: () => void;
  /** t-5483: the window's link is not live, so the agent's state is as last known: its pill says no "· N min". */
  stale?: boolean;
  /** t-10673: the agent's machine is not connected (after a restart, until its Agora connects again): a prompt would not go through,
   *  so the box keeps what is typed and sends nothing until the machine is back. */
  machineAway?: boolean;
  /** t-11614 slice 2 (M5): the frame draws the agent's usage button itself (a pane's meta row), so the chat bar does not repeat it. */
  usage?: boolean;
  /** M6: no chat bar (the phone): the frame's top bar says the state and has usage, and History opens from the agent's ⋯ menu. */
  bar?: boolean }) {
  const actions = useContext(ChatActionsContext);
  const canClose = !!useContext(CloseAgentContext);
  const [text, setText] = useState('');
  const [sent, setSent] = useState<'ok' | 'queued' | 'typed' | PromptFailure | undefined>();
  // t-13602: the refusal of the last message that was refused with no words of its own here, to say what happened.
  const [refused, setRefused] = useState<PromptResult | undefined>();
  const [returned, setReturned] = useState<Returned | undefined>();
  // The line makes the composer higher, so the requests pinned above it move, when it comes and when it goes.
  useMovesCards(returned);
  // Counts each answer, so a second "Sent." within the note's time is said for its whole time too.
  const [sentSeq, setSentSeq] = useState(0);
  useEffect(() => {
    if (sent !== 'ok') return;
    const timer = setTimeout(() => setSent(undefined), SENT_NOTE_MS);
    return () => clearTimeout(timer);
  }, [sent, sentSeq]);
  // #908: the newest entry id held when the person last sent: a user entry newer than it is theirs (it has arrived).
  const [sentMark, setSentMark] = useState(0);
  const [busy, setBusy] = useState(false);
  // At most MAX_LINES entries are held; older ones are dropped and counted, so a stream of new ids cannot grow memory or the per-chunk work.
  const [held, setHeld] = useState<{ lines: ChatLine[]; trimmed: number }>({ lines: [], trimmed: 0 });
  const lines = held.lines;
  const [earlierOpen, setEarlierOpen] = useState<{ agent: string; trigger: HTMLButtonElement }>();
  const earlierSource = agent.chatEarlierHistory ? source?.earlier : undefined;
  const freshNotice = useMemo(() => {
    if (!earlierSource) return;
    for (let i = lines.length - 1; i >= 0; i--) {
      const line = lines[i];
      if (line?.kind === 'notice' && line.code === 'agent.started_again') return line;
    }
  }, [earlierSource, lines]);
  // F519067: a prompt the node dropped without the person keeps its words in its notice; "Send again" puts them back in the composer.
  const sendAgain = (words: string) => {
    const next = withWordsBack(text, words);
    caretTo.current = next.length;
    setText(next); setCaret(next.length);
    field.current?.focus();
  };
  const dropped = (line: ChatLine) => {
    const d = droppedWords(line);
    if (!d) return notice(line);
    const held = lines.some((l) => l.id === d.id && l.role === 'user');
    return <DroppedPrompt line={line} held={held} onSendAgain={send && !agent.closed && !machineAway ? sendAgain : undefined}>{notice(line)}</DroppedPrompt>;
  };
  const drawNotice = (line: ChatLine) => line.id === freshNotice?.id ? (
    <div className="flex flex-col items-start gap-1">
      {notice(line)}
      <button type="button" className="kit-btn kit-btn--ghost min-h-11" onClick={(event) => {
        setEarlierOpen({ agent: agent.id, trigger: event.currentTarget });
      }}>{t('chat-archive-open')}</button>
    </div>
  ) : dropped(line);
  const [shown, setShown] = useState(PAGE);
  // ADR-0089 decision 4 (M3.3): pages older than what the node's live snapshot held, from its transcript, while the source can ask. Ids
  // start at 1 and run on across restarts, so a conversation whose oldest entry held is the first has nothing older to offer (agent-160);
  // a terminal agent's first is its session file's start (`startsConversation`).
  const [asking, setPast] = useState<'more' | 'loading' | 'none' | 'failed'>('more');
  // The oldest entry held when the machine said that nothing older remains. A new snapshot can hold only later ones (t-17828): the pages
  // before them can be asked for again.
  const [beginsAt, setBeginsAt] = useState<number>();
  const oldestHeld = lines[0]?.id;
  const past = asking === 'none' && beginsAt !== undefined && oldestHeld !== undefined && oldestHeld > beginsAt ? 'more' : asking;
  const oldestNow = useRef(oldestHeld);
  oldestNow.current = oldestHeld;
  // t-13964: whether this source has answered once (its first snapshot), and an ended agent's conversation asked for from its machine's
  // file when that answer was empty (a node keeps an ended agent's conversation only on disk after its restart).
  const [answered, setAnswered] = useState(false);
  const [recovered, setRecovered] = useState<'idle' | 'asking' | 'failed' | 'done'>('idle');
  // t-13964 (agent-305): an ended agent's subscription that an older node refuses (it no longer knows the agent after its restart) or
  // never answers: the wait ends, at once on that refusal and after ENDED_READ_MS of silence, and says the conversation can't be shown,
  // never that nothing was said. The source goes on asking, so an answer that comes later still shows. A live agent waits as before.
  const [unknownHere, setUnknownHere] = useState(false);
  // t-19522: a live agent's conversation the machine refused or could not give (net/live.ts asks again every 2 s by itself), and whether
  // its first answer is late enough to say that it is being read (never for the ordinary open of a few tens of milliseconds).
  const [liveRefused, setLiveRefused] = useState(false);
  const [liveSlow, setLiveSlow] = useState(false);
  const [silentLong, setSilentLong] = useState(false);
  const [waitGen, setWaitGen] = useState(0);
  const [follow, setFollow] = useState<Follow>(start);
  // The "/" menu: where the caret is, which command is highlighted, and whether Escape closed it for what is typed now.
  const [caret, setCaret] = useState(0);
  const [slashAt, setSlashAt] = useState(0);
  const [slashOff, setSlashOff] = useState(false);
  // Stopping the turn, and dropping the queue (which asks first, because it also stops the turn).
  const [stopping, setStopping] = useState<'busy' | 'accepted' | undefined>();
  const [stopFailed, setStopFailed] = useState<string | undefined>(); // the words of why the turn did not stop
  const [dropAsk, setDropAsk] = useState(false);
  const log = useRef<HTMLDivElement>(null);
  const linkHint = useLinkHint();
  const field = useRef<HTMLTextAreaElement>(null);
  const jumpButton = useCallback((el: HTMLButtonElement | null) => {
    if (el) return () => onButtonRemoval(el, () => log.current);
  }, []);
  const stopButton = useCallback((el: HTMLButtonElement | null) => {
    if (el) return () => onButtonRemoval(el, () => field.current);
  }, []);
  const pinned = useRef<HTMLDivElement>(null);
  // #1082: a pane too short for a request card and the conversation draws what it waits on as one row (`PinnedShort`).
  const pane = useRef<HTMLDivElement>(null);
  const short = useBelow(pane, SHORT_PANE_PX, 'height');
  const caretTo = useRef<number | undefined>(undefined);
  useEffect(() => {
    const input = field.current;
    if (!input || !send || agent.closed) return;
    return registerClipboardTarget(input, (pasted) => {
      if (field.current !== input || input.disabled) return false;
      const start = input.selectionStart;
      const next = input.value.slice(0, start) + pasted + input.value.slice(input.selectionEnd);
      caretTo.current = start + pasted.length;
      setText(next);
      setCaret(caretTo.current);
      setSlashOff(true);
      setSlashAt(0);
      return true;
    }, { label: visible(agent.name), machine: visible(agent.machine) || undefined, kind: 'draft' });
  }, [agent.id, agent.closed, agent.name, agent.machine, send]);
  const seen = useRef(0);
  // Older entries are being drawn above the reader: the height before, and the diff to scroll to once they are in.
  const before = useRef<number | undefined>(undefined);
  const goAfter = useRef<(() => void) | undefined>(undefined);
  const [finding, setFinding] = useState<string>();
  const findButton = useRef<HTMLButtonElement>(null);
  // A pane addresses its own conversation, even with the same agent in two panes.
  const header = useContext(ChatHead);
  const searchAsked = useSyncExternalStore(searchAsk.subscribe, searchAsk.get, searchAsk.get);
  useEffect(() => {
    if (!searchAsked || searchAsked !== (bar ? header?.scope : agent.id)) return;
    searchAsk.done();
    setFinding(agent.id);
  }, [bar, searchAsked, agent.id, header?.scope]);
  // #1060: what the scroll handler and the size observer need without waiting for a render: whether the log follows, its sizes when last
  // seen, and whether the log itself was just resized (the scroll event of an offset the resize clamped can come a frame later, with the
  // sizes already back).
  const followingNow = useRef(true);
  const seenSize = useRef<Size | undefined>(undefined);
  const resizing = useRef(false);
  // The reader just clicked in the log (opened a fold, asked for more output): the size change that follows is theirs, not a resize.
  const readerActed = useRef(false);
  const composedAt = useRef(0);

  // ADR-0114 Amendment B (B5): a plugin's prepared text. This box registers while drawn, so a plugin never overwrites what it holds, and
  // takes a prepared text only while empty. The text is marked by the plugin's name until it is sent or the box is empty; it is never
  // sent by itself: Send and Enter work only once the person has put the keyboard in the box themselves (the window never moves it there
  // for a plugin) and after the surface's dwell, and for an agent that acts without asking the first Send asks once more.
  const [fromPlugin, setFromPlugin] = useState<{ name: string; dev: boolean } | undefined>();
  const [pluginArmed, setPluginArmed] = useState(false);
  const [pluginSettled, setPluginSettled] = useState(false);
  const [riskAsk, setRiskAsk] = useState(false);
  // The extra question's Send holds for the dwell from when it appears, so a second click meant for Send (the question moves the
  // layout) cannot answer it (T44).
  const [riskReady, setRiskReady] = useState(false);
  // A plugin's text longer than the box shows is read to its end before it can go: a harmless top must not hide what follows it.
  const [pluginSeen, setPluginSeen] = useState(true);
  const textNow = useRef(text);
  textNow.current = text;
  const sendGen = useRef(0);
  const asked = useRef<Asked | undefined>(undefined);
  // The message on its way now, for a page that goes away before its answer (F518531).
  const flying = useRef<Asked | undefined>(undefined);
  useEffect(() => { if (asked.current && asked.current.body !== textNow.current.trim()) asked.current = undefined; }, [text]);
  const busyRef = useRef(false);
  // ADR-0199 step 2b (docs/ux/image-paste.md section 5): a chat agent whose machine and kind take images gets an image button; picked,
  // pasted and dropped images wait as thumbnails and go with the next message. A viewer's window and a closed agent get none.
  const imagesFor = useContext(ComposerImagesContext);
  const imageStatus = send && !agent.closed ? imagesFor?.(agent) : undefined;
  const imageTarget = typeof imageStatus === 'string' ? undefined : imageStatus;
  const generation = useRef(draftsCleared()).current;
  const [imagesLost, setImagesLost] = useState(false);
  const lostNow = useRef(imagesLost);
  lostNow.current = imagesLost;
  // t-17828: an ended agent's too: its unsent words are there to read again after another page or a reload, until it runs again.
  const draftSource = send ? source : undefined;
  const images = useComposerImages(agent.id);
  // ADR-0199 Amendment B: on a machine that takes images with no words, an image alone is a message (Send goes without words).
  const imagesAlone = !!imageTarget?.wordless && images.images.length > 0;
  const imagesBlocked = imagesLost || (!imageTarget && images.images.length > 0);
  const { restore: restoreImages, isReading: imagesComing } = images;
  const imagesNow = useRef(images.images);
  imagesNow.current = images.images;
  const imagePick = useRef<HTMLInputElement>(null);
  const [imagesSending, setImagesSending] = useState(0);
  // The text stays editable until the send settles. Image sends already have their own progress line.
  const [waitingFor, setWaitingFor] = useState<string>();
  useEffect(() => {
    if (!busy || imagesSending > 0) return;
    const timer = setTimeout(() => setWaitingFor(agent.id), 1500);
    return () => { clearTimeout(timer); setWaitingFor(undefined); };
  }, [busy, agent.id, imagesSending]);
  const waiting = busy && waitingFor === agent.id;
  // A stop's own count (audit F274): a prompt sent while a stop is on its way does not strand the stop's answer.
  const stopGen = useRef(0);
  const stopPhase = useRef<'busy' | 'accepted' | undefined>(undefined);
  const stopTimer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  useEffect(() => () => {
    sendGen.current++;
    stopGen.current++;
    busyRef.current = false;
    stopPhase.current = undefined;
    clearTimeout(stopTimer.current);
  }, []);
  // Another agent in the same box: what was being sent, typed, asked or prepared by a plugin belongs to the one before. Declared before
  // the drafts effects so it runs first: the box is empty again when the new agent's waiting draft is picked, and that draft stays. Not on
  // the first draw (nothing belongs to another agent then, and a draft prepared before the box was drawn must stay).
  const shownAgent = useRef(agent.id);
  useEffect(() => {
    if (shownAgent.current === agent.id) return;
    shownAgent.current = agent.id;
    sendGen.current++;
    stopGen.current++;
    busyRef.current = false;
    stopPhase.current = undefined;
    clearTimeout(stopTimer.current);
    stopTimer.current = undefined;
    textNow.current = '';
    setBusy(false);
    setImagesSending(0);
    setImagesLost(false);
    setSent(undefined);
    setSentMark(0);
    setText('');
    setStopping(undefined);
    setStopFailed(undefined);
    setDropAsk(false);
    setFromPlugin(undefined);
    setPluginArmed(false);
    setPluginSettled(false);
    setPluginSeen(true);
    setRiskAsk(false);
  }, [agent.id]);
  const sourceNow = useRef(draftSource);
  sourceNow.current = draftSource;
  const pluginNow = useRef(fromPlugin);
  pluginNow.current = fromPlugin;
  useLayoutEffect(() => {
    if (!draftSource) return;
    const saved = remembered(draftSource);
    if (saved?.agent === agent.id) composerDrafts.delete(draftSource);
    if (saved?.agent === agent.id && saved.text && !textNow.current) {
      textNow.current = saved.text;
      setText(saved.text);
    }
    // Here, not in the first draw's state: the window swaps a layout in one commit, drawing the new composer before the old one's
    // cleanup below has kept its draft.
    if (saved?.agent === agent.id && saved.images.length > 0 && imagesNow.current.length === 0) restoreImages(saved.images);
    if (saved?.agent === agent.id && saved.missingImages) setImagesLost(true);
    if (saved?.agent === agent.id && saved.asked?.body === textNow.current.trim()) asked.current = saved.asked;
    const told = leftNotes.get(draftSource);
    leftNotes.delete(draftSource);
    setReturned(told?.agent === agent.id && told.generation === draftsCleared() ? told.note : undefined);
    const drawn = { agent: agent.id, say: setReturned };
    drawnBoxes.set(draftSource, drawn);
    return () => {
      if (drawnBoxes.get(draftSource) === drawn) drawnBoxes.delete(draftSource);
      // t-17828: a message sent from this chat before the person left and came back, which did not go while this box was drawn: it waits
      // here for a press of its Send again or the next visit, and what this box held goes under it, never over it.
      const waits = remembered(draftSource);
      const failed = waits?.agent === agent.id ? waits : undefined;
      const keep = (draft: ComposerDraft) => rememberComposer(draftSource, failed ? withLater(failed, draft) : draft, generation);
      const text = pluginNow.current ? '' : textNow.current;
      // t-17782: a picture not read yet when the box is left stays behind; the draft says that one is missing.
      const missing = lostNow.current || imagesComing();
      if (!busyRef.current && (text || imagesNow.current.length > 0 || missing)) {
        keep({ agent: agent.id, text, images: imagesNow.current, missingImages: missing, asked: sameDraft(asked.current, text, imagesNow.current) });
      } else if (busyRef.current) {
        // F518901: left while a message is on its way, what the box got after Send is the person's (`go` keeps it when the box stays):
        // words that no longer read as that message, images it did not carry. Not the message itself: its answer settles it (`keepUnsent`).
        const carried = flying.current?.images ?? [];
        const later = text.trim() !== flying.current?.body ? text : '';
        const added = imagesNow.current.filter((i) => !carried.includes(i));
        if (later.trim() || added.length > 0 || missing) keep({ agent: agent.id, text: later, images: added, missingImages: missing });
        else if (!failed) forgetLeft(agent.id, generation);
      } else if (!failed) forgetLeft(agent.id, generation);
      asked.current = undefined;
    };
  }, [draftSource, agent.id, restoreImages, imagesComing, generation]);
  const reloadKey = `prompt:${agent.id}`;
  useEffect(() => {
    if (!send) return;
    const saved = takeReloadDraft(reloadKey) as { text?: unknown; key?: unknown; images?: unknown; missingImages?: boolean; plugin?: { name?: unknown; dev?: unknown } } | undefined;
    // This composer holds its own draft now; what was kept for it as a left chat goes (t-13750), after it was taken back above.
    keepLeftDraft(reloadKey);
    if (saved && typeof saved.text === 'string' && !textNow.current) {
      textNow.current = saved.text;
      setText(saved.text);
      const restored = readDraftImages(saved.images);
      if (saved.missingImages || !restored) setImagesLost(true);
      if (restored?.length) restoreImages(restored);
      if (typeof saved.key === 'string' && restored && !saved.missingImages) {
        asked.current = { body: saved.text.trim(), images: restored, key: saved.key };
        setSent('unanswered');
      }
      if (saved.plugin) {
        const { name, dev } = saved.plugin;
        if (typeof name === 'string' && typeof dev === 'boolean') {
          setFromPlugin({ name, dev });
          setPluginArmed(false);
          setPluginSettled(false);
          setPluginSeen(false);
        }
      }
    }
    return registerReloadDraft(reloadKey, (leaving, budget) => {
      if ((busyRef.current || imagesComing()) && !leaving) return draftBusy;
      const box: ComposerDraft = { agent: agent.id, text: textNow.current, images: imagesNow.current, missingImages: lostNow.current || imagesComing(),
        asked: busyRef.current ? flying.current : asked.current };
      // t-17861: a message that did not go waits beside the box, which hides its copy among the chats left: it is stored with the box's words.
      const waits = sourceNow.current && remembered(sourceNow.current);
      const draft = waits?.agent === agent.id ? withLater(waits, box) : box;
      const list = draft.images.slice(0, COMPOSER_MAX_IMAGES);
      const key = sameDraft(draft.asked, draft.text, draft.images)?.key;
      if (!draft.text && !list.length && !draft.missingImages) return;
      const pictures = draftImages(list, budget);
      // A draft whose images are not kept is no longer the message that went: it loses its key (t-13424 with t-13750).
      const missing = draft.missingImages || list.length < draft.images.length || 'missingImages' in pictures;
      // Images waiting now that do not fit hold the update's Reload (`saveReloadDrafts`); a loss from an earlier reload is said in the chat
      // already and does not (agent-305).
      return { text: draft.text, plugin: pluginNow.current, ...(!missing && { key }), ...pictures, ...(missing && { missingImages: true }),
        ...('missingImages' in pictures && { imagesNotKept: true }) };
    });
  }, [reloadKey, agent.id, send, restoreImages, imagesComing]);
  useEffect(draftMoved, [text, busy, images.images, images.reading, imagesLost]);
  useEffect(() => drafts.register(agent.id, () => textNow.current), [agent.id]);
  // Inside the desktop app, a file dropped on the chat of an agent on this machine goes into the message box at the caret, quoted as in
  // a terminal; nothing is sent until the person sends it (net/desktopDrop.ts). On the chat of another machine's agent whose composer
  // takes images, the shell hands over each dropped image's bytes and they wait with the others (t-11708, t-11721).
  const [dropNote, setDropNote] = useState<DropNote | undefined>(undefined);
  const dropMachine = send && !agent.closed ? machineKey(agent) : undefined;
  const dropImages = imageTarget !== undefined;
  const addImages = images.add;
  useEffect(() => {
    const el = pane.current;
    if (!el || dropMachine === undefined) return;
    let timer: number | undefined;
    // A drop's images are read after it (the app hands them over one by one): one that ends after this chat showed another agent is
    // dropped, never put in that agent's box (agent-249's M1).
    let live = true;
    const off = registerDropPane(el, {
      machine: dropMachine,
      take: (ins) => {
        const now = textNow.current, box = field.current;
        const at = Math.min(box?.selectionStart ?? now.length, now.length);
        const next = now.slice(0, at) + ins + now.slice(box?.selectionEnd ?? at);
        textNow.current = next;
        caretTo.current = at + ins.length;
        setText(next); setCaret(at + ins.length);
        box?.focus();
      },
      ...(dropImages ? { takeImages: (files: File[], refused: readonly DropRefusal[]) => { if (!live) return; void addImages(files, refused); field.current?.focus(); } } : {}),
      note: (n) => { setDropNote(n); window.clearTimeout(timer); timer = window.setTimeout(() => setDropNote(undefined), DROP_NOTE_MS); },
    });
    return () => { live = false; off(); window.clearTimeout(timer); setDropNote(undefined); };
  }, [dropMachine, agent.id, dropImages, addImages]);
  useEffect(() => {
    if (!send || agent.closed) return;
    const pick = () => {
      if (textNow.current.trim() !== '') return;
      const d = drafts.take(agent.id);
      if (!d) return;
      setText(d.text);
      setFromPlugin(d.plugin);
      // A box that had the keyboard already (an empty one the person was in) still waits for them to come back to it.
      setPluginArmed(false);
      setPluginSettled(false);
      setPluginSeen(false);
      setRiskAsk(false);
    };
    pick();
    return drafts.subscribe(pick);
  }, [agent.id, agent.closed, send]);
  useEffect(() => {
    if (!fromPlugin || pluginSettled) return;
    const timer = setTimeout(() => setPluginSettled(true), ATTENTION_DWELL_MS);
    return () => clearTimeout(timer);
  }, [fromPlugin, pluginSettled]);
  useEffect(() => { if (fromPlugin && text === '') { setFromPlugin(undefined); setRiskAsk(false); } }, [text, fromPlugin]);
  useEffect(() => {
    if (!riskAsk) { setRiskReady(false); return; }
    const timer = setTimeout(() => setRiskReady(true), ATTENTION_DWELL_MS);
    return () => clearTimeout(timer);
  }, [riskAsk]);
  // Read to the end: the whole text fits the box, or the person scrolled the box to its end.
  const readToEnd = () => {
    const el = field.current;
    if (!el || pluginSeen) return;
    if (el.scrollTop + el.clientHeight >= el.scrollHeight - 2) setPluginSeen(true);
  };
  const readNow = useRef(readToEnd);
  readNow.current = readToEnd;
  useLayoutEffect(readToEnd);
  const pluginRisky = !!fromPlugin && (!!agent.skipsPermissions || actsFreely(agent.session));
  /** Whether a plugin's text is held back: the person has not put the keyboard in the box yet, or the dwell since it arrived runs. */
  const pluginHolds = !!fromPlugin && (!pluginArmed || !pluginSettled || !pluginSeen);
  const pluginLines = fromPlugin ? text.split('\n').length : 0;
  const all = useMemo(() => transcript(lines), [lines]);
  const mine = useQuestions(all);
  const railRoom = useRailRoom(log, bar && mine.length > 1);
  const [listing, setListing] = useState<string>();
  const listAsked = useSyncExternalStore(questionsAsk.subscribe, questionsAsk.get, questionsAsk.get);
  useEffect(() => {
    if (bar || listAsked !== agent.id) return;
    questionsAsk.done();
    setListing(agent.id);
  }, [bar, listAsked, agent.id]);
  // F519065: History says "Nothing said yet." only when the chat holds the conversation from its beginning, as the log does.
  const empty = historyEmpty({ source: !!source, away: machineAway && !agent.closed, machine: agent.machine, older: !stale && !!source?.older, lines, trimmed: held.trimmed, past });
  const view = useMemo(() => windowed(all, shown), [all, shown]);
  // The newest item the agent is on: prompts still waiting are drawn after everything (#908) and are not it.
  const last = [...view.items].reverse().find((i) => !(i.kind === 'user' && i.line.queued));
  // t-16001: an edit and its diff are one, and calls and thoughts in a row are one work line. `took`: from the prompt a turn answers to the
  // last thing it did.
  const rows = useMemo(() => groupTurns(view.items).map((row, i, all) => {
    if (row.kind !== 'turn') return { row };
    const paired = pairDiffs(row.items);
    const before = all[i - 1];
    return { row, items: workLines(paired.items) as TurnItem[], attached: paired.attached, took: before?.kind === 'user' ? turnMs(before.line.atMs, row.items) : undefined,
      changed: row.items.flatMap((x) => (x.kind === 'diff' ? [x.line] : [])) };
  }), [view.items]);
  const newestSteps = [...rows].reverse().flatMap((r) => [...(r.items ?? [])].reverse()).find((i) => i.kind === 'steps');
  const changes = useMemo(() => lines.filter((l) => l.role === 'agent' && l.kind === 'diff'), [lines]);
  const queue = useMemo(() => queueState(lines), [lines]);
  const waitingCount = queue.waiting.length;
  const arrived = useMemo(() => lines.some((l) => l.role === 'user' && l.id > sentMark), [lines, sentMark]);
  const modelId = agent.session?.currentModel;
  const model = agent.session?.models.find((m) => m.id === modelId)?.name || undefined;
  const offered = agent.session?.commands;
  const commands = useMemo(() => uniqueCommands(offered ?? []), [offered]);

  const olderGen = useRef(0);
  useEffect(() => {
    olderGen.current += 1;
    if (!source) return;
    // t-5500: a pane drawn again (another place and back) starts from what this source last gave the window. Offline the source gives
    // nothing until the link is back, and an empty pane would say "Nothing said yet" under a list that keeps the last view.
    setHeld(keptLines.get(source) ?? { lines: [], trimmed: 0 }); setShown(PAGE); setFollow(start); seen.current = 0; setPast(source.older ? 'more' : 'none'); setBeginsAt(undefined);
    setAnswered(false); setRecovered('idle'); setUnknownHere(false); setLiveRefused(false);
    const sub = source.connect((incoming, replace) => { if (replace) setAnswered(true); setLiveRefused(false); setHeld((h) => {
      const t = trimLines(replace ? rejoin(h.lines, incoming) : mergeLines(h.lines, incoming));
      if (t.lines === h.lines) return h; // nothing new: nothing redraws
      const next = { lines: t.lines, trimmed: (replace ? 0 : h.trimmed) + t.dropped };
      keptLines.set(source, next);
      return next;
    }); }, (code) => { if (code === 'agent.not_found') setUnknownHere(true); else setLiveRefused(true); });
    return () => {
      olderGen.current += 1;
      sub.close();
    };
  }, [source]);

  // To the newest entry, remembering the sizes it was pinned at: the scroll event this causes is then not taken for a resize.
  // With no line yet (t-16175) there is no end to follow: the empty page stands at its top, scrolls as the reader likes, and the first line
  // begins the following.
  const noLines = useRef(true);
  noLines.current = lines.length === 0;
  const pin = useCallback(() => { const el = log.current; if (!el) return; if (!noLines.current) el.scrollTop = el.scrollHeight; seenSize.current = sizeOf(el); }, []);

  // Older entries were drawn above the reader (it runs when `shown` changes, which is when they appear): keep the same line in view, never
  // leave the position for a later streamed chunk to consume. Then a pending "go to this file" finishes.
  useLayoutEffect(() => {
    const el = log.current;
    if (!el) return;
    if (before.current !== undefined) { el.scrollTop = keepPosition(el.scrollTop, before.current, el.scrollHeight); before.current = undefined; seenSize.current = sizeOf(el); }
    else if (followingNow.current) pin();
    const go = goAfter.current;
    goAfter.current = undefined;
    go?.();
  }, [shown]); // eslint-disable-line react-hooks/exhaustive-deps

  // The reader is at the bottom: new entries keep them there (one jump, never smooth: a smooth scroll fights the next chunk). Otherwise
  // nothing moves and the pill counts what arrived. An entry that only changed in place (a call that finished) adds none to the count and
  // moves nothing: `lines.length` is the same.
  useLayoutEffect(() => {
    const el = log.current;
    const total = held.trimmed + lines.length;
    const added = total - seen.current;
    seen.current = total;
    if (!el) return;
    if (follow.following) pin();
    else if (added > 0) setFollow((f) => grew(f, added));
  }, [lines, agent.state]); // eslint-disable-line react-hooks/exhaustive-deps
  useLayoutEffect(() => { followingNow.current = follow.following; }, [follow.following]);
  // A scroll while following that came with a size change of the log or its content (a window or pane resize, the composer growing) is the
  // browser moving the offset, not the reader: back to the bottom, still following (#1060). Any other scroll is the reader's.
  const onScroll = useCallback(() => {
    const el = log.current;
    if (!el || noLines.current) return;
    if (followingNow.current && !readerActed.current && (resizing.current || resized(seenSize.current, el))) { pin(); return; }
    seenSize.current = sizeOf(el);
    const bottom = atBottom(el);
    followingNow.current = bottom;
    setFollow((f) => scrolled(f, bottom));
  }, [pin]);
  // Leaving the tail on purpose (older entries, a file's change, a fold opened) is the reader moving: the resize rule must not pull them back.
  const leave = useCallback(() => { followingNow.current = false; setFollow((f) => scrolled(f, false)); }, []);
  // The log or its content changed size: while following it stays on the newest entry, even when the resize sends no scroll event. A change
  // of the log's own height also marks the next frames' scroll events as the resize's (one more frame for a late clamp). A change right
  // after the reader clicked in the log is theirs: the fold they opened stays under the pointer, and the log leaves the tail if it is now
  // off its bottom.
  useEffect(() => {
    const el = log.current;
    if (!el || typeof ResizeObserver === 'undefined') return;
    const frames = { resizing: 0, acted: 0 };
    const forTwoFrames = (flag: { current: boolean }, key: keyof typeof frames) => {
      flag.current = true;
      cancelAnimationFrame(frames[key]);
      frames[key] = requestAnimationFrame(() => { frames[key] = requestAnimationFrame(() => { flag.current = false; }); });
    };
    const observer = new ResizeObserver(() => {
      if (laidOut(seenSize.current) && el.clientHeight !== seenSize.current.clientHeight) forTwoFrames(resizing, 'resizing');
      if (noLines.current) { seenSize.current = sizeOf(el); return; }
      if (followingNow.current && readerActed.current) { seenSize.current = sizeOf(el); if (!atBottom(el)) leave(); return; }
      if (followingNow.current) pin(); else seenSize.current = sizeOf(el);
    });
    observer.observe(el);
    if (el.firstElementChild) observer.observe(el.firstElementChild);
    const acted = () => forTwoFrames(readerActed, 'acted');
    el.addEventListener('click', acted, true);
    return () => { observer.disconnect(); el.removeEventListener('click', acted, true); cancelAnimationFrame(frames.resizing); cancelAnimationFrame(frames.acted); };
  }, [pin, leave]);
  // t-13964 (agent-305): an ended agent whose machine answered with no entries: its newest page is asked for once (ChatHistory from the
  // newest, `before_entry_id` 0), and again once its machine is back. "Load earlier" goes on from the oldest entry that came.
  // Each ask has its own number, raised when the machine or this window's own link goes away: an answer to an older ask only brings
  // its lines, never a state, so a refusal that arrives after the link went never stops the ask once it is back (agent-305).
  const askGen = useRef(0);
  useEffect(() => { if (machineAway || stale) { askGen.current += 1; setRecovered('idle'); } }, [machineAway, stale]);
  useEffect(() => {
    if (!agent.closed || !source?.older || machineAway || stale || !answered || lines.length > 0 || recovered !== 'idle') return;
    const gen = olderGen.current;
    const ask = ++askGen.current;
    const current = () => olderGen.current === gen && askGen.current === ask;
    setRecovered('asking');
    const timer = window.setTimeout(() => { if (current()) setRecovered((r) => r === 'asking' ? 'failed' : r); }, ENDED_READ_MS);
    source.older(0).then(({ lines: found, more }) => {
      window.clearTimeout(timer);
      if (olderGen.current !== gen) return;
      if (found.length > 0) {
        setHeld((h) => ({ lines: mergeLines(h.lines, found), trimmed: h.trimmed }));
        setShown((n) => n + found.length);
        setPast(more ? 'more' : 'none'); setBeginsAt(found[0]?.id);
      }
      if (askGen.current === ask || found.length > 0) setRecovered('done');
    }, () => { window.clearTimeout(timer); if (current()) setRecovered('failed'); });
  }, [agent.closed, source, machineAway, stale, answered, lines.length, recovered]);

  useEffect(() => {
    setSilentLong(false);
    if (!agent.closed || !source || answered || machineAway || stale) return;
    const timer = window.setTimeout(() => setSilentLong(true), ENDED_READ_MS);
    return () => window.clearTimeout(timer);
  }, [agent.closed, source, answered, machineAway, stale, waitGen]);
  const unread = !!agent.closed && !!source && !answered && (unknownHere || silentLong);
  useEffect(() => {
    setLiveSlow(false);
    if (agent.closed || !source || answered) return;
    const timer = window.setTimeout(() => setLiveSlow(true), LOADING_SHAPE_AFTER_MS);
    return () => window.clearTimeout(timer);
  }, [agent.closed, source, answered]);
  // t-19522: a live agent's empty conversation is not "Nothing said yet" before its machine has answered: late, it is being read; refused, it
  // could not be read (asked again by itself). An answer with lines, or the first snapshot, ends both.
  const liveUnread = !agent.closed && !!source && !answered && liveRefused;
  const liveWaiting = !agent.closed && !!source && !answered && !liveRefused;
  const liveReading = liveWaiting && liveSlow;
  // An ended agent's empty chat says it is being read until its machine has answered, never "Nothing said yet." meanwhile (F519065).
  const reading = !!agent.closed && !!source && !unread && (!answered || (!!source.older && recovered !== 'done' && recovered !== 'failed'));
  const readAgain = () => { setRecovered('idle'); setUnknownHere(false); setWaitGen((g) => g + 1); };
  // Back at the newest entry, only the newest page stays drawn (t-16010): what "Show earlier" or a way to an older file had drawn would
  // make every later change of the log slow. Nothing held is dropped; "Show earlier" draws it again.
  const toLatest = () => { pin(); followingNow.current = true; setFollow(jumped()); setShown(PAGE); };
  const earlier = () => { before.current = log.current?.scrollHeight; leave(); setShown((n) => n + PAGE); };
  // The page before the oldest entry held, put in place above it; the reader's line stays where it was (`before`).
  const loadOlder = () => {
    const oldest = lines[0]?.id;
    if (!source?.older || oldest === undefined || past === 'loading') return;
    const gen = olderGen.current;
    setPast('loading');
    source.older(oldest).then(({ lines: older, more }) => {
      if (olderGen.current !== gen) return;
      // A snapshot that came meanwhile holds only later entries: this page would leave a hole before them. It is asked for again.
      if (oldestNow.current !== oldest) { setPast('more'); return; }
      before.current = log.current?.scrollHeight;
      leave();
      setHeld((h) => ({ lines: mergeLines(h.lines, older), trimmed: h.trimmed }));
      setShown((n) => n + older.length);
      setPast(more && older.length > 0 ? 'more' : 'none'); setBeginsAt(older[0]?.id ?? oldest);
    }, () => { if (olderGen.current === gen) setPast('failed'); });
  };
  // Pressed in a turn (`from`), a file goes to that turn's own change of it; from anywhere else, to its last one.
  const reveal = (path: string, from?: Element): boolean => {
    const target = [...((from?.closest('[data-turn]') ?? log.current)?.querySelectorAll<HTMLElement>('[data-diff-path]') ?? [])].reverse().find((d) => d.dataset.diffPath === path);
    if (!target) return false;
    // The change may sit in a row of a folded group: open every fold around it.
    for (let el: HTMLElement | null = target; el; el = el.parentElement) if (el instanceof HTMLDetailsElement) el.open = true;
    target.scrollIntoView?.({ block: 'center' });
    const el = log.current;
    if (el && !atBottom(el)) leave();
    return true;
  };
  // A file whose change is older than what is drawn: draw earlier entries (keeping the position), then go to it.
  const goTo = (path: string, from?: Element) => { if (!reveal(path, from) && view.hidden > 0) { goAfter.current = () => { reveal(path); }; earlier(); } };
  // A permission record points at the pinned request below the conversation: take the reader there (the request stays where it is answered).
  const showRequest = approvals ? () => { const el = pinned.current; if (el) { el.scrollIntoView?.({ block: 'nearest' }); el.focus(); } } : undefined;

  const go = async (confirmed = false) => {
    // t-17782: Send is not ready while a picture is being read, so no message leaves without one that was added before it.
    if (pluginHolds || imagesComing()) return;
    if (fromPlugin && pluginRisky && !confirmed) { setRiskAsk(true); return; }
    setRiskAsk(false);
    const body = text.trim();
    // `/exit` and `/quit` end this agent (after a confirm in the page); they are never sent as text, unless the agent offers a command of that name.
    if (canClose && !agent.closed && isCloseCommand(body, commands)) { closeAsk.ask(agent.id, 'pane'); setText(''); return; }
    if (imagesBlocked) return;
    if ((!body && !imagesAlone) || !send || busyRef.current || agent.closed || machineAway) return;
    // t-13750: a message that would wait behind the turn may be 64 KiB at most; a longer one is not sent and stays, with why and what helps.
    const tooLong = utf8Bytes(body) > MAX_QUEUED_PROMPT_BYTES;
    if (tooLong && (working || waitingCount > 0)) { setRefused(undefined); setSent('too_long'); setSentSeq((n) => n + 1); return; }
    busyRef.current = true;
    setReturned((was) => (was?.why === 'typed' ? undefined : was));
    const gen = ++sendGen.current;
    setBusy(true);
    setSentMark(lines.length ? (lines[lines.length - 1] as ChatLine).id : 0);
    // The images go with this message: those shown at Send, to the agent shown at Send (one added while it goes waits for the next one).
    const carried = imageTarget ? images.images : [];
    // t-12566: the box is gone, or shows another agent, when the answer comes. A message that did not go is this agent's draft again.
    // A person already back in this chat is told there, and what they are typing is left alone (t-17861).
    const prepared = !!pluginNow.current;
    const again = sameDraft(asked.current, body, carried);
    const key = again?.key ?? newRequestKey();
    flying.current = { body, images: carried, key };
    // Unanswered now, or refused as not connected: the machine's link may have ended after the message arrived, so nobody has said yet
    // what became of it, and the same words go again under the same key (t-13602). The machine keeps the keys in memory only: a resend
    // across its restart can still arrive twice (docs/backlog/follow-ups.md).
    const stillAsked = (r: boolean | PromptResult): Asked | undefined =>
      typeof r !== 'boolean' && !r.ok && (r.unanswered || r.code === 'node.offline') ? { body, images: carried, key } : undefined;
    const keepUnsent = (r?: boolean | PromptResult) => {
      if (!draftSource || prepared) return;
      const kept = remembered(draftSource);
      if (!kept) rememberComposer(draftSource, { agent: agent.id, text, images: carried, asked: r === undefined ? undefined : stillAsked(r) }, generation);
      // F518901, t-17828: words typed after Send, here or on a later visit, were kept when the box was left; the message that did not go
      // comes back before them.
      else if (kept.agent === agent.id) rememberComposer(draftSource, withLater({ agent: agent.id, text, images: carried }, kept), generation);
      const drawn = drawnBoxes.get(draftSource);
      // Every message that waits, not only this one: two may have failed.
      const waits = remembered(draftSource);
      if (drawn?.agent !== agent.id || waits?.agent !== agent.id) return;
      const res = typeof r === 'object' ? r : undefined;
      const why = r !== undefined && stillAsked(r) ? 'unanswered' : promptFailure(res?.code);
      drawn.say({ why, refused: why === 'failed' ? res : undefined, words: waits.text.trim() });
    };
    // Refused, but its words may stand in the agent's own input box, and may still go from there by themselves. The composer lets them go as
    // for a message that went, so they are never sent a second time, and says where to look. A person who left meanwhile is told in this chat,
    // at once or when they come back to it.
    let left = false;
    const sayLeft = () => {
      if (!left || !draftSource || generation !== draftsCleared()) return;
      const note: Returned = { why: 'typed', words: prepared ? '' : body };
      const drawn = drawnBoxes.get(draftSource);
      if (drawn?.agent === agent.id) drawn.say(note);
      else leftNotes.set(draftSource, { agent: agent.id, note, generation });
    };
    const deliver = async (ids?: readonly Uint8Array[]) => {
      const answer = await send(agent, body, ids, key);
      if (typeof answer === 'boolean' || !leftTyped(answer.code, answer.params)) return answer;
      left = true;
      return { ok: true };
    };
    let r: boolean | PromptResult;
    try {
      if (imageTarget && carried.length > 0) {
        setImagesSending(carried.length);
        const shipped = await images.ship(imageTarget, carried, deliver);
        if (sendGen.current !== gen) { if ('note' in shipped) keepUnsent(); else if (!went(shipped.result)) keepUnsent(shipped.result); else sayLeft(); return; }
        setImagesSending(0);
        // Nothing was sent: the images' note says why, and the message and its images stay.
        if ('note' in shipped) { busyRef.current = false; setBusy(false); setSent(undefined); return; }
        r = shipped.result;
      } else {
        r = await deliver();
      }
    } catch {
      if (sendGen.current !== gen) { keepUnsent(); return; }
      busyRef.current = false;
      setBusy(false);
      setImagesSending(0);
      setRefused(undefined);
      setSent(promptFailure(undefined));
      setSentSeq((n) => n + 1);
      return;
    }
    if (sendGen.current !== gen) { if (!went(r)) keepUnsent(r); else sayLeft(); return; }
    const res: PromptResult = typeof r === 'boolean' ? { ok: r } : r;
    asked.current = stillAsked(r);
    if (res.ok) {
      // At once, not at the next draw: a person who leaves before it takes the box away, and what was sent must not be kept as a draft.
      if (textNow.current.trim() === body) textNow.current = '';
      imagesNow.current = imagesNow.current.filter((i) => !carried.includes(i));
    }
    busyRef.current = false;
    setBusy(false);
    // The machine refused it as unreadable: a long one met a turn the window did not know of yet (t-13750).
    const outcome = left ? 'typed' : res.ok ? (res.queued ? 'queued' : 'ok') : asked.current ? 'unanswered'
      : res.code === 'protocol.invalid_message' && tooLong ? 'too_long' : promptFailure(res.code);
    setRefused(outcome === 'failed' ? res : undefined);
    setSent(outcome);
    setSentSeq((n) => n + 1);
    // Only what was sent is cleared: text typed while the send was in flight stays.
    if (res.ok) { setExpanded(undefined); setText((now) => (now.trim() === body ? '' : now)); toLatest(); }
  };
  /** t-17861: puts the message that did not go back into the box, before what is written there; the person sends it. */
  const takeBack = () => {
    if (!draftSource || busyRef.current || pluginNow.current || imagesComing()) return;
    setReturned(undefined);
    const failed = remembered(draftSource);
    if (failed?.agent !== agent.id) return;
    composerDrafts.delete(draftSource);
    forgetLeft(agent.id, generation);
    const next = withLater(failed, { agent: agent.id, text: textNow.current, images: imagesNow.current });
    textNow.current = next.text;
    caretTo.current = next.text.length;
    asked.current = sameDraft(next.asked, next.text, next.images);
    setSent(undefined);
    setText(next.text); setCaret(next.text.length);
    if (next.images.length > 0) restoreImages(next.images);
    if (next.missingImages) setImagesLost(true);
    field.current?.focus();
  };
  // The composer grows with what is typed, up to a limit, then scrolls.
  // t-16001: `expanded` is what the person chose for this message; without a choice the box is the large one while its text is longer than
  // COMPOSER_ROWS (`grown`: lines the text wraps to count too, so that is measured, and holds until the box is empty).
  const [expanded, setExpanded] = useState<boolean | undefined>(undefined);
  const [grown, setGrown] = useState(false);
  const typedRows = text.split('\n').length;
  const large = expanded ?? (grown || typedRows > COMPOSER_ROWS);
  const blank = text === '';
  useEffect(() => { if (blank) setGrown(false); }, [blank]);
  // t-11614: one row at rest, as many as the text has up to 8 (12 in the large box).
  const rowCount = Math.min(large ? 12 : COMPOSER_ROWS, typedRows);
  const form = useRef<HTMLFormElement>(null);
  const narrow = useBelow(form, COMPOSER_NARROW_PX, 'width');
  // t-16001: "Enter sends, Shift+Enter…" is Send's tooltip and the text box's description, so a reader hears it; it takes no room.
  const hintId = useId();
  useComposerClear(form);
  // An ended agent takes no request: its box goes, unless it holds a draft, which stays readable (and can be copied) but not sent.
  const boxShown = !!send && (!agent.closed || text !== '');
  const fitBox = useRef(() => {});
  // The box also grows with lines the text wraps to, not only with the ones typed: a one-line text in a narrow pane is read whole, never
  // hidden past the first row (the plugin's read-to-end hold counted on that, e2e-plugin-prepare). Its CSS max-height still caps it,
  // and past that it scrolls. A layout without sizes (a test's) keeps the rows.
  useLayoutEffect(() => {
    const el = field.current;
    if (!el) return;
    let width = el.clientWidth;
    const fit = () => {
      // Measuring takes the box back to its rows for a moment. The log above is taller in that moment, and the browser cuts its offset to
      // the shorter way; the box then has its height again, no size has changed for an observer to see, and the log would stand that much
      // above its end (t-18152). Its offset is put back as it was, for a reader who scrolled up as well as for one at the end.
      const above = el.style.height !== '' ? log.current : null;
      const offset = above?.scrollTop ?? 0;
      el.style.height = '';
      if (el.scrollHeight > el.clientHeight + 1) el.style.height = `${el.scrollHeight}px`;
      const line = parseFloat(getComputedStyle(el).lineHeight);
      if (line > 0 && el.scrollHeight > (COMPOSER_ROWS + 0.9) * line) setGrown(true);
      // Only a cut is undone: an offset past either end (a phone's bounce) is left to the browser, whose glide a write would stop.
      if (above && above.scrollTop < Math.min(offset, above.scrollHeight - above.clientHeight)) above.scrollTop = offset;
    };
    // Fitted, the box may show its whole text: the plugin's read-to-end hold is measured again then, or its line would ask to scroll a
    // text that has nothing left to scroll. A box that is not drawn (0 px) shows nobody anything.
    fitBox.current = () => { fit(); if (el.clientHeight > 0) readNow.current(); };
    fitBox.current();
    if (typeof ResizeObserver === 'undefined') return;
    // A new width wraps the text again; a height change is the fit's own, or a higher window's, which can show the text whole.
    const ro = new ResizeObserver(() => {
      if (el.clientWidth !== width) { width = el.clientWidth; fitBox.current(); } else if (el.clientHeight > 0) readNow.current();
    });
    ro.observe(el);
    return () => ro.disconnect();
  }, [text, rowCount, large, boxShown]);
  // A font that arrives late wraps the text again at the same width. An effect of its own, so typing asks for nothing more.
  useEffect(() => onFontsLoaded(() => fitBox.current()), []);
  // t-10753: with its machine away the session row says so, not the last state it reported ("Idle").
  const away = shownState(agent, machineAway ? { online: false } : undefined);
  const working = agent.state === 'working' && !agent.closed;
  // #908: the groups of calls whose turn is over: a later prompt went, or the agent is in no turn (idle or finished, not `unknown`)
  // and has been for STOP_GRACE_MS (its state and its entries come on separate streams, and a call's last update can be held 150 ms).
  // What still says it runs there is drawn stopped.
  const inTurn = !agent.closed && agent.state !== 'idle' && agent.state !== 'finished';
  const [outOfTurn, setOutOfTurn] = useState(!inTurn);
  useEffect(() => {
    if (inTurn) { setOutOfTurn(false); return; }
    const timer = setTimeout(() => setOutOfTurn(true), STOP_GRACE_MS);
    return () => clearTimeout(timer);
  }, [inTurn]);
  const turnOver = !inTurn && outOfTurn;
  const endedCalls = useMemo(() => {
    const over = endedGroups(view.items, !turnOver);
    return new Set(view.items.flatMap((i) => (i.kind === 'steps' && over.has(i.id) ? i.lines.map((l) => l.id) : [])));
  }, [view.items, turnOver]);
  // Rows before this one belong to a turn that is over: a later prompt of the person's was sent.
  const lastSent = rows.reduce((n, { row }, i) => (row.kind === 'user' && !row.line.queued ? i : n), -1);
  // A stop belongs to the prompt it tried to end, including when a later turn begins before its answer arrives. Use the whole held
  // conversation: showing earlier rows, or a long turn pushing its prompt out of the visible window, does not start a different turn.
  const turnPrompt = all.reduce<string | undefined>((id, item) => item.kind === 'user' && !item.line.queued ? item.id : id, undefined);
  useEffect(() => {
    stopGen.current++;
    stopPhase.current = undefined;
    clearTimeout(stopTimer.current);
    stopTimer.current = undefined;
    setStopping(undefined);
    setStopFailed(undefined);
    setDropAsk(false);
  }, [inTurn, turnPrompt]);
  // The call that runs now is drawn in the last turn's work line when that line ends the log; the line at the log's end then only tells it.
  const newestTurn = [...rows].reverse().find((r) => r.row.kind === 'turn');
  const atEnd = newestTurn?.items?.[newestTurn.items.length - 1];
  const drawnLive = working && atEnd?.kind === 'steps' && atEnd.lines.some((l) => l.status === 'in_progress');
  // Steady handlers, so a change's card or a turn's line of files is not drawn again while the agent writes.
  const goNow = useRef(goTo); goNow.current = goTo;
  const goFile = useCallback((path: string, from?: Element) => goNow.current(path, from), []);
  const reviewNow = useRef(onReview); reviewNow.current = onReview;
  const canReview = !!onReview;
  const review = useMemo(() => (canReview ? () => reviewNow.current?.() : undefined), [canReview]);

  // ADR-0090. The window cannot read a node's capabilities, so "this node speaks the rich form" is what it has seen: rich entries, the
  // agent's settings or commands, or a prompt answered in the rich form. Stop turn is offered only then, while the agent works.
  const rich = isRich(lines) || !!actions.rich?.has(agent.id) || !!agent.session?.config?.length || commands.length > 0;
  const canStop = !!actions.cancelTurn && rich && working;
  const stopTurn = async (dropQueue: boolean) => {
    // Once a plain stop is accepted, a person may still drop the queue before its first prompt goes. Only another plain stop waits.
    if (!actions.cancelTurn || stopPhase.current === 'busy' || (!dropQueue && stopPhase.current === 'accepted')) return;
    clearTimeout(stopTimer.current);
    stopTimer.current = undefined;
    stopPhase.current = 'busy';
    // An answer for an agent no longer shown, or for an earlier stop, changes nothing here; a rejection reads as a failed stop.
    const gen = ++stopGen.current;
    setStopping('busy');
    setStopFailed(undefined);
    let accepted = false;
    try {
      const r = await actions.cancelTurn(agent.id, dropQueue);
      if (stopGen.current !== gen) return;
      // Its own words where it has them (t-13602), else what happened from the shared words, and whether the turn was stopped.
      if (r !== true) setStopFailed(turnStopWords(typeof r === 'string' || (typeof r === 'object' && 'code' in r) ? r : '', agent.machine || undefined));
      if (r === true) {
        // The adapter acknowledged the command before telling the agent. Wait for this turn's end, with a bounded wait if its state
        // never arrives. Expiry permits a retry; it is not evidence that the stop failed.
        accepted = true;
        stopPhase.current = 'accepted';
        setStopping('accepted');
        setDropAsk(false);
        stopTimer.current = setTimeout(() => {
          if (stopGen.current !== gen) return;
          stopPhase.current = undefined;
          stopTimer.current = undefined;
          setStopping(undefined);
        }, STOP_FEEDBACK_MS);
      }
    } catch {
      if (stopGen.current === gen) setStopFailed(t('turn-stop-failed'));
    } finally {
      if (stopGen.current === gen && !accepted) { stopPhase.current = undefined; setStopping(undefined); }
    }
  };

  // The "/" menu: open while the first word starts with "/" and the agent offers commands that fit; never in a closed agent.
  const query = slashQuery(text, caret);
  const matches = useMemo(() => (query === undefined || commands.length === 0 ? [] : filterCommands(commands, query)), [query, commands]);
  const menuOpen = matches.length > 0 && !slashOff && !agent.closed;
  const at = Math.min(slashAt, Math.max(0, matches.length - 1));
  // "@" (t-16001): a file's name, wherever a word starts. "/" is for the first word only, so the two never fit at once.
  const canAt = !!send && !agent.closed;
  const atFiles = useAtFiles(canAt ? actions.files?.(agent) : undefined, text, caret, lines, agent.worktree?.path);
  const filesOn = canAt && !!actions.files?.(agent);
  const fileOpen = !menuOpen && atFiles.choices.length > 0 && !slashOff;
  const takeFile = (i: number) => {
    const c = atFiles.choices[i];
    if (!c || !atFiles.q) return;
    const next = applyFile(text, caret, atFiles.q, c);
    caretTo.current = next.caret;
    setText(next.text); setCaret(next.caret);
    field.current?.focus();
  };
  const take = (i: number) => {
    const c = matches[i];
    if (!c) return;
    const next = applyCommand(text, caret, c);
    caretTo.current = next.caret;
    setText(next.text); setCaret(next.caret); setSlashAt(0);
    field.current?.focus();
  };
  useEffect(() => {
    if (caretTo.current === undefined || !field.current) return;
    field.current.setSelectionRange(caretTo.current, caretTo.current);
    caretTo.current = undefined;
  }, [text]);
  // t-16001: what "+" beside the box holds. The names in the "/" menu start the message, so "/" goes in front of what is typed.
  const moreOf = (): MenuItem[] => [
    ...(imageTarget ? [{ label: t('image-add'), title: t('image-add-label', { count: COMPOSER_MAX_IMAGES }), icon: 'image' as const, run: () => imagePick.current?.click() }] : []),
    ...(commands.length > 0 ? [{ label: t('prompt-commands'), hint: '/', icon: 'terminal' as const, run: () => {
      if (!text.startsWith('/')) setText(text === '' ? '/' : `/ ${text}`);
      caretTo.current = 1; setCaret(1); setSlashOff(false); setSlashAt(0);
      field.current?.focus();
      if (text.startsWith('/')) field.current?.setSelectionRange(1, 1);
    } }] : []),
    ...(filesOn ? [{ label: t('prompt-file'), hint: '@', icon: 'files' as const, run: () => {
      const from = Math.min(caret, text.length);
      const put = `${from > 0 && !/\s$/.test(text.slice(0, from)) ? ' ' : ''}@`;
      caretTo.current = from + put.length;
      setText(text.slice(0, from) + put + text.slice(from)); setCaret(from + put.length); setSlashOff(false);
      field.current?.focus();
    } }] : []),
    { label: t(large ? 'prompt-shrink' : 'prompt-expand'), icon: large ? 'restore' as const : 'maximize' as const, run: () => { setExpanded(!large); if (!fromPlugin) field.current?.focus(); } },
  ];
  // An empty conversation's command chips (t-11614 F12): "/command " goes in front of whatever is in the box, the box takes the focus,
  // nothing is sent.
  const pickCommand = (c: CommandModel) => {
    const next = applyCommand('', 0, c);
    caretTo.current = next.caret;
    setText(next.text + text); setCaret(next.caret);
    field.current?.focus();
  };
  // Its cards (t-16175): the request goes under what the person typed; a second card takes the place of the first one's untouched request.
  const cardText = useRef<{ before: string; text: string }>(undefined);
  const pickCard = (request: string) => {
    const before = cardText.current?.text === text ? cardText.current.before : text;
    const next = withWordsBack(before, request);
    cardText.current = { before, text: next };
    caretTo.current = next.length;
    setText(next); setCaret(next.length);
    field.current?.focus();
  };
  // To one message (t-16198), by its item's id: what is held but not drawn is drawn first, as far as it needs. Only the log scrolls, and the
  // box of a long code block or a wide table that `within` (a match in the message) stands in; neither when it is in sight already. No fold
  // to open: a turn draws questions and answers beside its folds, only calls, thoughts and older plans stand inside one (ChatEntry).
  const allNow = useRef(all); allNow.current = all;
  const revealLine: RevealLine = useCallback((id, within) => {
    const show = (): boolean => {
      const root = log.current;
      const entry = root?.querySelector<HTMLElement>(`[data-line="${id.slice(1)}"]`);
      if (!root || !entry) return false;
      const range = within?.(entry);
      const place = () => range?.getClientRects?.()[0] ?? entry.getBoundingClientRect();
      const inner = range?.startContainer.parentElement?.closest<HTMLElement>('[data-scroll-box]');
      if (inner) bringInto(inner, place());
      bringInto(root, place(), false);
      if (!atBottom(root)) leave();
      return true;
    };
    if (show()) return;
    const at = allNow.current.findIndex((i) => i.id === id);
    if (at < 0) return;
    goAfter.current = show;
    leave();
    setShown((n) => shownFor(allNow.current.length, at, n, PAGE));
  }, [leave]);
  // The plan strip (F10) takes the reader to the latest plan's card, opening any fold around it.
  const toPlan = () => {
    const target = [...(log.current?.querySelectorAll<HTMLElement>('[data-plan]') ?? [])].pop();
    if (!target) { if (view.hidden > 0) earlier(); return; }
    for (let el: HTMLElement | null = target; el; el = el.parentElement) if (el instanceof HTMLDetailsElement) el.open = true;
    target.scrollIntoView?.({ block: 'center' });
    const el = log.current;
    if (el && !atBottom(el)) leave();
  };
  const wordsOf = (s: 'ok' | 'queued' | 'typed' | PromptFailure) => t({ ok: agent.terminal === true && !agent.surfaceUnknown ? 'prompt-sent-terminal' : 'prompt-sent', queued: 'prompt-queued', typed: 'prompt-typed', full: 'prompt-queue-full', no_answer: 'prompt-no-answer', exited: 'prompt-agent-exited', unanswered: 'prompt-unanswered', failed: 'prompt-failed', too_long: 'prompt-queue-too-long' }[s]);
  const failedWords = (r: PromptResult | undefined) => refusalSentence(r, PROMPT_OUTCOME, agent.machine || undefined);
  const sentText = sent && (sent !== 'queued' || queuedNote(sent, waitingCount, arrived, working)) && wordsOf(sent);
  const sentWords = sent === 'failed' ? failedWords(refused) : sentText;
  const said = !busy && sentWords ? sentWords : undefined;

  const olderNow = held.trimmed === 0 && lines[0] !== undefined && !startsConversation(lines[0].id) && source?.older && past !== 'none' && !machineAway ? { state: past, load: loadOlder } : undefined;

  // ADR-0199 Amendment C: always mounted, so that a machine that begins or ends offering its pictures costs no draft and no focus.
  const kept = agent.chatPictures ? source?.pictures : undefined;
  const picturesAway = machineAway || !!stale;
  const pictures = useMemo(() => kept && { ...kept, away: picturesAway }, [kept, picturesAway]);

  const tools = (
        <div className="ms-auto flex items-center gap-1.5">
          {header === undefined && usage && <AgentQuotaButton agent={agent} summary className="ide-chip h-7 gap-2 hover:border-accent pointer-coarse:min-h-11" />}
          {mine.length > 1 && !railRoom && <button type="button" className="ide-iconbtn pointer-coarse:size-11" onClick={() => setListing(agent.id)} aria-label={t('chat-questions')} title={t('chat-questions')} data-question-list-open><Icon name="person" className="size-4" /></button>}
          {lines.length > 0 && <button ref={findButton} type="button" className="ide-iconbtn pointer-coarse:size-11" aria-expanded={finding === agent.id} onClick={() => setFinding((f) => f === agent.id ? undefined : agent.id)} aria-label={t('chat-find-open')} title={t('chat-find-open')} data-chat-search-open><Icon name="search" className="size-4" /></button>}
          <ConversationHistory agentId={header?.scope} fallbackFocus={header ? () => log.current : undefined} key={agent.id} items={all} name={agent.name} older={stale ? undefined : source?.older} empty={empty} />
        </div>
  );
  return (
    <PictureSourceContext.Provider value={pictures}>
    <div ref={pane} data-chat-pane="" className="flex h-full min-h-0 flex-col bg-surface-0">
      {/* Keyed by the agent: another agent on screen gets a fresh bar, so nothing left open carries over; usage updates keep it. */}
      {bar ? header !== undefined ? header.slot && createPortal(tools, header.slot) : <div className="@container flex flex-none flex-wrap items-center gap-2 border-b border-line bg-surface-1 px-3 py-1.5" data-chat-header>
        <div className="min-w-0 flex-auto">
        <SessionBar key={agent.id} part="status" agentKey={agent.id} session={agent.session ?? NO_SESSION} startedMs={stale || machineAway ? undefined : agent.startedMs} disabled={agent.closed} state={agent.closed ? undefined : away.state} stateWord={away.short} tokens={agent.tokens} />
        </div>
        {tools}
      </div> : <ConversationHistory key={agent.id} items={all} name={agent.name} older={stale ? undefined : source?.older} agentId={agent.id} trigger={false} empty={empty} />}
      {finding === agent.id && <ChatSearch key={agent.id} items={all} log={log} reveal={revealLine} onClose={() => { setFinding(undefined);
        const button = findButton.current;
        button?.focus();
        if (!button || document.activeElement !== button) log.current?.focus(); }}
        older={olderNow} />}
      {listing === agent.id && <QuestionList items={all} list={mine} reveal={revealLine} older={olderNow} onClose={() => setListing(undefined)} />}
      <div className="relative flex min-h-0 flex-1 flex-col">
        {linkHint.hint}
        <div ref={log} onScroll={onScroll} {...linkHint.on} className={`min-h-0 flex-1 overflow-y-auto px-3 py-3 ${follow.following ? '' : 'scroll-pb-14'}`} aria-live="polite" aria-label={t('chat-log')} role="log" tabIndex={0}>
          <div className={`mx-auto flex max-w-(--chat-column) flex-col gap-3 [&>*]:shrink-0 ${lines.length === 0 ? 'min-h-full' : ''}`}>
            {lines.length === 0 && !(machineAway && !agent.closed) && (send && !agent.closed
              ? <EmptyChat agentId={agent.id} name={agent.name} accent={agent.accent} kind={agent.kind || agent.name} commands={commands} onPick={pickCommand} cards={<ChatStartCards agent={agent} onPick={pickCard} />} note={!source ? t('prompt-intro-watching') : liveUnread ? t('chat-ended-unread') : undefined} />
              // t-13964: an ended agent is never invited to take a request; with its machine away, its conversation shows once it is back.
              : <p className="muted m-0" data-chat-empty-line="" role={reading ? 'status' : undefined}>
                {agent.closed && machineAway ? t('terminal-past-away', { name: isolated(agent.machine) })
                // An ended agent's conversation is being read, or could not be: never "Nothing said yet." before that is known (F519065).
                : reading || liveReading ? t('chat-older-loading')
                : liveUnread ? t('chat-ended-unread')
                : liveWaiting ? ''
                : agent.closed && source && (recovered === 'failed' || unread) ? <>{t('chat-ended-unread')} <button type="button" className="link pointer-coarse:min-h-11" onClick={readAgain} data-ended-retry="">{t('changes-retry')}</button></>
                : t(source ? (send && !agent.closed ? 'chat-empty' : 'chat-empty-watching') : (send && !agent.closed ? 'prompt-intro' : 'prompt-intro-watching'))}</p>)}
            {held.trimmed > 0 && <p role="note" className="muted m-0 self-center text-xs" data-trimmed>{t('chat-trimmed', { count: held.trimmed })}</p>}
            {view.hidden > 0 && <button type="button" className="button justify-self-center self-center px-3 py-1 text-xs" onClick={earlier}>{t('chat-earlier-items', { count: view.hidden })}</button>}
            {view.hidden === 0 && held.trimmed === 0 && lines[0] !== undefined && !startsConversation(lines[0].id) && source?.older && past !== 'none' && (
              <button type="button" className="button justify-self-center self-center px-3 py-1 text-xs" onClick={loadOlder} disabled={past === 'loading' || machineAway} aria-busy={past === 'loading'} data-older>
                {t(past === 'loading' ? 'chat-older-loading' : past === 'failed' ? 'chat-older-failed' : 'chat-older')}
              </button>
            )}
            {rows.map(({ row, items, attached, took, changed }, at) => {
              if (row.kind !== 'turn' || !items) return row.kind === 'turn' ? null : <Item key={row.id} item={row} notice={drawNotice} queued={row.kind === 'user' ? (queue.notSent.has(row.line.id) ? 'not-sent' : row.line.queued ? 'waiting' : undefined) : undefined} />;
              const over = turnOver || at < lastSent;
              const end = items[items.length - 1];
              // A group right before a request that waits for you, or whose agent ended with an error, opens and says so.
              const draw = (item: TurnItem, i: number) => <Item key={item.id} item={item} running={working && !over && item === end} live={working && !over && item === end} ended={item.kind === 'steps' && item.lines.some((l) => endedCalls.has(l.id))} diffs={attached}
                lastReply={over && item === end && !changed?.length} tookMs={over && item === end ? took : undefined}
                flag={item.kind === 'steps' ? flagOf(agent, item === newestSteps && at > lastSent, item.lines, over ? undefined : items[i + 1]) : undefined} onShowRequest={showRequest} onReview={review} notice={drawNotice} />;
              return <Turn key={row.id} name={agent.name}>{items.map(draw)}<FilesChanged lines={changed ?? []} onGo={goFile} onReview={review} /></Turn>;
            })}
            {working && lines.length > 0 && <WorkingLine lines={lines} drawn={drawnLive} />}
            {earlierSource && earlierOpen?.agent === agent.id && <EarlierChat downloadable={!stale} load={earlierSource} trigger={earlierOpen.trigger} close={() => setEarlierOpen(undefined)} />}
            {/* More than one turn changed files, or one that is not drawn did: the whole conversation's files, after the last turn's own. */}
            {rows.every((r) => (r.changed?.length ?? 0) < changes.length) && <FilesChanged lines={changes} whole onGo={goFile} onReview={review} />}
          </div>
        </div>
        {railRoom && mine.length > 1 && <QuestionBars key={`b${agent.id}`} items={allNow} list={mine} log={log} reveal={revealLine} />}
        {!follow.following && lines.length > 0 && (
          <button type="button" ref={jumpButton} onClick={toLatest} className="terminal-jump absolute bottom-2 start-1/2 -translate-x-1/2 transition-opacity motion-reduce:transition-none">
            <Icon name="chevronDown" className="size-3.5" />{follow.unseen > 0 ? t('chat-jump-new', { count: follow.unseen }) : t('chat-jump')}
          </button>
        )}
      </div>
      <PhoneNoticeSpace priority={1} />
      <div className="flex flex-none flex-col gap-(--chat-stack-gap) px-4 pt-2 pb-3.5">
      {approvals && <div ref={pinned} tabIndex={-1} className="mx-auto max-h-[40vh] w-full max-w-(--chat-column) overflow-y-auto outline-none" data-pinned-approvals><PinnedShort.Provider value={short}>{approvals}</PinnedShort.Provider></div>}
      {queue.waiting.length > 0 && !agent.closed && (
        <div className="mx-auto flex w-full max-w-(--chat-column) flex-col gap-1.5" data-queue>
          <div className="flex flex-wrap items-center gap-x-2.5 gap-y-1 text-xs text-muted">
            <span className="ide-chip h-5.5 px-2 font-sans text-ink" role="status">{t('queue-count', { count: queue.waiting.length })}</span>
            {/* The waiting prompt is the person's own text; shown as text, cut to one line. */}
            <span className="min-w-0 flex-1 truncate" title={(queue.waiting[0] as ChatLine).text} dir="auto">“{(queue.waiting[0] as ChatLine).text}”</span>
            <span className="max-md:hidden">{t('queue-note')}</span>
            {actions.cancelTurn && rich && !dropAsk && <button type="button" className="text-xs underline underline-offset-2 hover:text-ink" onClick={() => setDropAsk(true)}>{t('queue-drop')}</button>}
          </div>
          {dropAsk && (
            <div role="alertdialog" aria-label={t('queue-drop-title')} className="flex flex-wrap items-center gap-x-3 gap-y-1.5 rounded-s border border-danger/60 bg-surface-2 px-3 py-2">
              <div className="min-w-0 flex-1 basis-64 text-xs"><strong className="block">{t('queue-drop-title')}</strong><span className="text-muted">{t('queue-drop-body', { count: queue.waiting.length })}</span></div>
              <button type="button" className="button px-3 py-1 text-xs" disabled={stopping === 'busy'} onClick={() => void stopTurn(true)}>{t('queue-drop-yes')}</button>
              <button type="button" className="button button--primary px-3 py-1 text-xs" onClick={() => setDropAsk(false)}>{t('queue-drop-no')}</button>
            </div>
          )}
        </div>
      )}
      {!agent.closed && <PlanStrip lines={lines} turnOver={turnOver} onGo={toPlan} log={log} />}
      <form ref={form} className="relative mx-auto flex w-full max-w-(--chat-column) flex-none flex-col gap-2 rounded-l border border-(--chat-edge) bg-surface-1 p-2.5 shadow-card transition-colors focus-within:border-accent" onSubmit={(e) => { e.preventDefault(); void go(); }}
        {...(imageTarget ? {
          // Files dropped on the composer (in a browser; the desktop app's own drop puts paths in the box, net/desktopDrop.ts) wait as images.
          onDragOver: (e: ReactDragEvent) => { if (e.dataTransfer.types.includes('Files')) e.preventDefault(); },
          onDrop: (e: ReactDragEvent) => { if (e.dataTransfer.files.length === 0) return; e.preventDefault(); void images.add([...e.dataTransfer.files]); field.current?.focus(); },
        } : {})}>
        {menuOpen && (
          <ul id="slash-menu" role="listbox" aria-label={t('slash-menu')} className="absolute start-0 end-0 bottom-full z-20 m-0 mb-1.5 grid max-h-64 list-none gap-px overflow-y-auto rounded-m border border-line bg-surface-1 p-1 shadow-card">
            {matches.map((c, i) => (
              <li key={`${i}:${c.name}`} id={`slash-opt-${i}`} role="option" aria-selected={i === at} data-slash-option
                className={`flex min-h-9 cursor-pointer items-baseline gap-2.5 rounded-xs px-2.5 py-1.5 text-[0.8125rem] ${i === at ? 'bg-accent/15 text-ink' : 'text-muted hover:bg-surface-2'}`}
                // Pressing here must not move the caret out of the box before the choice is taken.
                onPointerDown={(e) => e.preventDefault()} onClick={() => take(i)}>
                <code dir="ltr" className="flex-none font-mono text-xs font-semibold text-ink">/{visible(c.name.replace(/^\/+/, ''))}</code>
                {c.inputHint && <span dir="auto" className="flex-none truncate text-xs text-muted italic max-md:hidden">{visible(c.inputHint)}</span>}
                <span dir="auto" className="min-w-0 flex-1 truncate text-xs">{visible(c.description)}</span>
              </li>
            ))}
          </ul>
        )}
        {fileOpen && <FileMenu choices={atFiles.choices} at={atFiles.at} take={takeFile} />}
        {atFiles.none && !menuOpen && !slashOff && <NoFiles />}
        {!send && !agent.closed && <p className="m-0 p-1 text-sm text-muted" data-watching>{t('prompt-watching')}</p>}
        {/* t-10983: the status is there before the machine goes away, so a screen reader says the line when it comes (one put in with its
            words is often not said). */}
        {send && !agent.closed && (machineAway
          ? <p role="status" className="m-0 px-1 text-xs text-muted" data-machine-away>{t('prompt-machine-away', { name: isolated(agent.machine) })}</p>
          : <p role="status" className="sr-only" />)}
        {fromPlugin && send && (
          <div className={`flex flex-wrap items-center gap-x-2 gap-y-1 px-1 text-xs ${pluginRisky ? 'text-danger' : 'text-muted'}`} data-plugin-draft="" data-risky={pluginRisky ? '' : undefined}>
            <PluginMark dev={fromPlugin.dev} />
            {/* The plugin's own name, checked as plain text with its manifest, never one of the window's words. */}
            <span dir="auto" className="font-medium text-ink">{fromPlugin.name}</span>
            <span>{t(pluginRisky ? 'plugin-draft-wrote-risky' : 'plugin-draft-wrote')}</span>
            {!pluginSeen && <span className="font-medium text-ink" data-plugin-draft-more="">{t('plugin-draft-more', { count: pluginLines })}</span>}
            <button type="button" className="underline underline-offset-2 hover:text-ink" onClick={() => setText('')} data-plugin-draft-clear="">{t('plugin-draft-clear')}</button>
          </div>
        )}
        {riskAsk && fromPlugin && (
          <div role="alertdialog" aria-label={t('plugin-draft-risk-title')} className="flex flex-wrap items-center gap-x-3 gap-y-1.5 rounded-s border border-danger/60 bg-surface-2 px-3 py-2" data-plugin-draft-ask="">
            <strong className="min-w-0 flex-1 basis-64 text-xs">{t('plugin-draft-risk-title')}</strong>
            <button type="button" className="button px-3 py-1 text-xs" disabled={!riskReady} onClick={() => { if (riskReady) void go(true); }} data-plugin-draft-yes="">{t('plugin-draft-risk-yes')}</button>
            <button type="button" className="button button--primary px-3 py-1 text-xs" onClick={() => setRiskAsk(false)}>{t('plugin-draft-risk-no')}</button>
          </div>
        )}
        {send && agent.closed && <p className="m-0 px-1 text-sm text-muted" data-closed-line>{t('prompt-closed')}</p>}
        {/* t-17861: a message sent on an earlier visit did not go, said where the person is now. Its Send again puts it back into the box; an
            agent that ended takes no message, so its words are there in full, to read. */}
        {returned && <div className="flex flex-wrap items-center gap-x-2 gap-y-1 px-1 text-xs text-danger" data-returned="">
          <span className="min-w-0 flex-1 basis-48"><span role="alert">{returned.why === 'failed' ? failedWords(returned.refused) : wordsOf(returned.why)}</span>
            {returned.words && <span dir="auto" className={`text-muted ${agent.closed ? 'block max-h-40 overflow-y-auto whitespace-pre-wrap break-words' : 'block truncate'}`} title={returned.words}>“{returned.words}”</span>}</span>
          {!agent.closed && returned.why !== 'typed' && <button type="button" className="kit-btn kit-btn--ghost shrink-0 pointer-coarse:min-h-11" disabled={busy || !!fromPlugin || images.reading} onClick={takeBack} data-returned-again="">{t('chat-send-again')}</button>}
        </div>}
        {imagesLost && <div role="alert" className="flex items-center gap-2 text-xs text-danger" data-draft-images-lost>
          {t('image-draft-lost')}
          <button type="button" className="shrink-0 underline pointer-coarse:min-h-11 pointer-coarse:min-w-11" onClick={() => setImagesLost(false)}>{t('image-draft-dismiss')}</button>
        </div>}
        {images.images.length > 0 && typeof imageStatus === 'string' && <p role="status" className="m-0 px-1 text-xs text-danger" data-image-blocked>
          {t(imageStatus === 'machine' ? 'image-off-machine' : 'image-off-kind')} {t('image-draft-remove')}
        </p>}
        {images.images.length > 0 && <ComposerImageRow images={images.images} onRemove={(key) => { images.remove(key); field.current?.focus(); }} />}
        {imageTarget && <input ref={imagePick} type="file" hidden multiple accept="image/png,image/jpeg,image/gif,image/webp" data-composer-image-pick
          onChange={(e) => { const picked = [...(e.currentTarget.files ?? [])]; e.currentTarget.value = ''; void images.add(picked); }} />}
        {boxShown && <textarea ref={field} value={text} onChange={(e) => { setText(e.target.value); setCaret(e.target.selectionStart); setSlashOff(false); setSlashAt(0); }}
          onSelect={(e) => setCaret(e.currentTarget.selectionStart)}
          onPaste={imageTarget ? (e) => {
            // A pasted image waits with the message; text pasted with it is still pasted.
            const files = [...e.clipboardData.files].filter((f) => f.type.startsWith('image/'));
            if (files.length === 0) return;
            if (!e.clipboardData.getData('text/plain')) e.preventDefault();
            void images.add(files);
          } : undefined}
          onFocus={() => { if (fromPlugin) setPluginArmed(true); }} onPointerDown={() => { if (fromPlugin) setPluginArmed(true); }} onScroll={readToEnd}
          aria-label={t('prompt-label')} aria-describedby={agent.closed ? undefined : hintId} placeholder={t(commands.length > 0 ? 'prompt-placeholder-commands' : 'prompt-label')} rows={expanded ? 12 : rowCount}
          {...(commands.length > 0 || filesOn ? { role: 'combobox' as const, 'aria-autocomplete': 'list' as const, 'aria-haspopup': 'listbox' as const, 'aria-expanded': menuOpen || fileOpen, 'aria-controls': menuOpen ? 'slash-menu' : fileOpen ? 'file-menu' : undefined, 'aria-activedescendant': menuOpen ? `slash-opt-${at}` : fileOpen ? `file-opt-${atFiles.at}` : undefined } : {})}
          className={`w-full resize-none border-0 bg-transparent p-1 text-ink outline-none focus-visible:outline-none ${large ? "max-h-[36dvh]" : "max-h-[24dvh]"}`}
          readOnly={agent.closed}
          onCompositionEnd={() => { composedAt.current = Date.now(); }}
          onKeyDown={(e) => {
            // The menu takes the arrows, Enter or Tab (to choose) and Escape; not while an input method is composing.
            const composing = e.nativeEvent.isComposing || e.keyCode === 229 || Date.now() - composedAt.current <= IME_GRACE_MS;
            if (menuOpen && !composing && !(canClose && e.key === 'Enter' && isCloseCommand(text, commands))) {
              if (e.key === 'ArrowDown' || e.key === 'ArrowUp') { e.preventDefault(); setSlashAt(stepIndex(at, e.key === 'ArrowDown' ? 1 : -1, matches.length)); return; }
              if ((e.key === 'Enter' && !e.shiftKey) || (e.key === 'Tab' && !e.shiftKey)) { e.preventDefault(); take(at); return; }
              if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); setSlashOff(true); return; }
            }
            if (fileOpen && !composing) {
              if (e.key === 'ArrowDown' || e.key === 'ArrowUp') { e.preventDefault(); atFiles.step(e.key === 'ArrowDown' ? 1 : -1); return; }
              if ((e.key === 'Enter' || e.key === 'Tab') && !e.shiftKey) { e.preventDefault(); takeFile(atFiles.at); return; }
              if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); setSlashOff(true); return; }
            }
            // Backspace at the very start of the box takes the last image back, as with chips.
            if (e.key === 'Backspace' && images.images.length > 0 && e.currentTarget.selectionStart === 0 && e.currentTarget.selectionEnd === 0 && !composing) {
              e.preventDefault();
              images.remove((images.images[images.images.length - 1] as { key: number }).key);
              return;
            }
            // Enter sends, Shift+Enter starts a new line; a key that only confirms an input method's candidate is not a send (Safari too).
            if (e.key === 'Enter' && !e.shiftKey && !composing) e.preventDefault();
            if (sendsOnEnter({ key: e.key, shiftKey: e.shiftKey, isComposing: e.nativeEvent.isComposing, keyCode: e.keyCode }, Date.now() - composedAt.current)) void go();
          }} />}
        <div className="flex items-end gap-3">
        <div className="flex min-w-0 flex-1 flex-wrap items-center gap-x-3 gap-y-1.5">
          {send && !agent.closed && <span className="inline-flex" data-composer-more><Menu label={t('prompt-more')} items={moreOf} align="start" className="ide-iconbtn pointer-coarse:size-11"><Icon name="plus" className="size-4" /></Menu></span>}
          {large && <span className="text-xs text-muted tabular-nums">{t('prompt-length', { count: text.length })}</span>}
          {agent.session && <SessionBar key={agent.id} part="controls" compact={narrow} agentKey={agent.id} launchSettings={agent.launchSettings} session={agent.session} disabled={agent.closed} choose={choose} setConfig={actions.setConfig} approvals={actions.approvals} launchedFree={agent.skipsPermissions} />}
          {/* With a session the bar draws the sign beside Mode (`launchedFree`); without one it leads the row. */}
          {!agent.session && <NoAskBadge agent={agent} look="tag" />}
          <AsksLessChip agent={agent} />
          <span className="flex-1" />
          {dropNote && <span role="status" className="text-xs text-ink" data-drop-note="">{t(dropNoteKey(dropNote))}</span>}
          {imageTarget && (imagesSending > 0
            ? <span role="status" className="text-xs text-muted" data-composer-images-note>{t('image-sending-count', { count: imagesSending })}</span>
            : images.reading ? <span role="status" className="text-xs text-muted" data-composer-images-note>{t('machine-jobs-output-reading')}</span>
            : images.note ? <span role="status" className="text-xs text-danger" data-composer-images-note>{composerNoteWords(images.note, images.leftOut, t)}</span>
            : images.images.length > 0 && !text.trim() && !imageTarget.wordless ? <span className="text-xs text-muted" data-composer-images-note>{t('image-needs-words')}</span>
            : null)}
          {/* One line, always there and empty until it speaks: a screen reader may miss one that comes together with its words. */}
          <span role="status" data-send-wait="" className={waiting ? 'text-xs text-muted' : said ? `text-xs ${sent === 'ok' || sent === 'queued' ? 'text-finished' : 'text-danger'}` : 'sr-only'}>{waiting ? t('prompt-waiting-confirmation') : said}</span>
          <span role="status" data-turn-stop-status="" className={stopping ? 'text-xs text-muted' : stopFailed ? 'text-xs text-danger' : 'sr-only'}>{stopping ? t('turn-stopping') : stopFailed}</span>
          {send && !agent.closed && <span id={hintId} className="sr-only" data-prompt-hint>{t('prompt-hint')}</span>}
          {!send && agent.closed && <span className="text-xs text-muted" data-prompt-hint>{t('prompt-closed')}</span>}
        </div>
          {/* At the end, as in other coding tools: an arrow up sends (while the agent works it queues), and while the agent works a square
              stops the turn. With nothing typed the square stands alone in Send's place; with something typed both are there (t-16001), Send
              where it always is. Stop turn ends this turn only: the agent stays and can be asked again, not the same as stopping the
              agent. Their names stay in words for a screen reader and in the tooltip. */}
          <div className="flex flex-none items-center gap-1.5">
          {canStop && <button key="stop" type="button" className={`${ROUND} bg-ink text-surface-1 hover:opacity-85`} ref={stopButton} aria-disabled={!!stopping || undefined} title={t('turn-stop-hint')} aria-label={`${t('turn-stop')}. ${t('turn-stop-hint')}`} onClick={() => void stopTurn(false)} data-stop-turn>
              <svg aria-hidden viewBox="0 0 16 16" className="size-3 fill-current"><rect x="3" y="3" width="10" height="10" rx="1.5" /></svg><span className="sr-only">{t('turn-stop')}</span>
            </button>}
          {send && !agent.closed && (!canStop || !!text.trim() || imagesAlone) && <button key="send" type="submit" className={`${ROUND} chat-send hover:brightness-110 disabled:bg-surface-2 disabled:text-muted disabled:hover:brightness-100`} title={`${t('prompt-send')}. ${t('prompt-hint')}`} disabled={imagesBlocked || images.reading || busy || (!text.trim() && !imagesAlone) || agent.closed || pluginHolds || machineAway} data-send>
              <Icon name="arrowUp" className="size-4" /><span className="sr-only">{t('prompt-send')}</span>
            </button>}
          </div>
        </div>
      </form>
      </div>
    </div>
    </PictureSourceContext.Provider>
  );
}
