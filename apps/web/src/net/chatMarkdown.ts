import { t } from '../i18n';
import { noticeText, type ChatLine, type EarlierChatPage } from './chat';

// ADR-0089 B. Both history readers return oldest first *within* each page.
// Read only the node's redacted pages, never the editor, live buffers or local drafts.
export type HistoryReader = (before: number, version: Uint8Array) => Promise<{ lines: ChatLine[]; more: boolean; archiveVersion?: EarlierChatPage['archiveVersion'] }>;
const MAX_ENTRIES = 4000;
const MAX_BYTES = 4 * 1024 * 1024;

function entry(line: ChatLine) {
  const title = {
    text: line.role === 'user' ? 'chat-you' : 'chat-agent', tool: 'tool-name', plan: 'chat-plan-label',
    thought: 'tool-think', permission: 'chat-md-permission', diff: 'chat-md-diff', notice: 'chat-md-notice',
  }[line.kind];
  const body = [
    line.path, line.kind === 'notice' ? noticeText(line, t)
      // ADR-0199 Amendment B: a message of images with no words says how many it carried, never an empty section.
      : !line.text && line.images?.length ? t('chat-images', { count: line.images.length }) : line.text,
    ...(line.steps?.map(step => (step.status === 'completed' ? '[x] ' : '[ ] ') + step.text) ?? []),
    line.output, line.outputCut && t('tool-output-cut'),
  ].filter(Boolean).join('\n');
  return { title, body };
}

// Keep every line literal, including nested fences, headings and links in tool results.
function section({ title, body }: ReturnType<typeof entry>) {
  let width = 3;
  for (const run of body.matchAll(/~{3,}/g)) width = Math.max(width, run[0].length + 1);
  const fence = '~'.repeat(width);
  return '## ' + t(title) + '\n\n' + fence + '\n' + body + '\n' + fence + '\n';
}

export async function chatMarkdown(read: HistoryReader, signal: AbortSignal, expectedVersion?: Uint8Array) {
  const newest: string[] = [];
  const encoder = new TextEncoder();
  let bytes = 0;
  let before = 0;
  let version = new Uint8Array(0);
  let truncated = false;
  pages: for (;;) {
    signal.throwIfAborted();
    const page = await read(before, version);
    signal.throwIfAborted();
    if (expectedVersion) {
      if (page.archiveVersion?.length !== 32 ||
          !page.archiveVersion.every((byte, i) => byte === expectedVersion[i])) throw new Error('chat.history_changed');
      version = new Uint8Array(page.archiveVersion);
    }
    if (!page.lines.length) throw new Error('chat.history_unavailable');
    for (let i = page.lines.length - 1; i >= 0; i--) {
      const line = page.lines[i]!;
      if (!Number.isSafeInteger(line.id) || line.id <= 0 || (before && line.id >= before)) throw new Error('chat.history_changed');
      const item = entry(line);
      const size = encoder.encode(item.body).length;
      if (bytes + size > MAX_BYTES) {
        truncated = true;
        break pages;
      }
      newest.push(section(item));
      before = line.id;
      bytes += size;
      if (newest.length === MAX_ENTRIES || bytes === MAX_BYTES) {
        truncated = i > 0 || page.more;
        break pages;
      }
    }
    if (!page.more) break;
  }
  return (truncated ? t('chat-md-cut') + '\n\n' : '') + newest.reverse().join('\n');
}
