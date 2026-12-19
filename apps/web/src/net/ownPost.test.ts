// t-6367 (ADR-0106 Amendment A): a person's own Team chat post is theirs by the person the hub's `Welcome` names, not only by the ids
// this window wrote: after a reload and in a second window it stays in "From me", says "You" and is not unread; an older hub names
// nobody, and then only this window's own posts are.
import { afterEach, describe, expect, it } from 'vitest';
import { agora } from '../gen/agora.js';
import { CONTROL_KIND, encodeFrame, EVENT_KIND, STREAM_CONTROL, STREAM_EVENTS } from './frame';
import { connectLive, type Socket } from './live';
import { welcomePerson } from './role';
import { isOwnPost, markMine, setMyPersonId } from './teamChatPost';
import { chatFolderView } from '../shell/ChatPlace';
import { passesFilter } from '../components/TeamChatMailbox';
import { fromLabel } from '../components/TeamChat';
import { t } from '../i18n';
import type { MessageModel } from './view';

const v1 = agora.v1;

const post = (messageId: string, personId: string, atMs: number): MessageModel => ({
  from: `person:${personId}`, to: '#team', body: `hello ${messageId}`, atMs, crossMachine: false,
  person: { messageId, personId, name: personId === 'u-2' ? 'Deniz' : 'Eda', delivered: 1, projectId: 'p' },
});
// t-11057: To me and From me are the mailbox's chips; an old folder address opens All messages on that chip, whose filter is `passesFilter`.
const folder = (item: string, messages: readonly MessageModel[]) => {
  const view = chatFolderView(item, [], messages, []);
  return view.shown.filter((m) => passesFilter(view.filter, m)).map((m) => m.person?.messageId);
};

afterEach(() => setMyPersonId(''));

describe('who a Welcome names (t-6367)', () => {
  it('reads the person, and nobody from a node\'s, an older hub\'s or a garbled one', () => {
    expect(welcomePerson(v1.Welcome.encode({ chosenGeneration: 1, personId: 'u-2' }).finish())).toBe('u-2');
    expect(welcomePerson(v1.Welcome.encode({ chosenGeneration: 1, peerId: 'n1' }).finish())).toBe('');
    expect(welcomePerson(new Uint8Array([0xff, 0xff, 0xff]))).toBe('');
  });

  it('the live connection says who on each Welcome, and nobody when an older hub\'s first frame is not one', async () => {
    class FakeSocket implements Socket {
      binaryType = '';
      onopen: (() => void) | null = null;
      onmessage: ((e: { data: unknown }) => void) | null = null;
      onclose: (() => void) | null = null;
      send() {}
      close() { this.onclose?.(); }
      deliver(streamId: number, kind: number, payload: Uint8Array) {
        const b = encodeFrame({ streamId, kind, payload });
        this.onmessage?.({ data: b.buffer.slice(b.byteOffset, b.byteOffset + b.byteLength) });
      }
    }
    const sockets: FakeSocket[] = [];
    const people: string[] = [];
    const live = connectLive({
      url: 'ws://hub/', token: 't', backoffMs: () => 0,
      socket: () => { const s = new FakeSocket(); sockets.push(s); return s; },
      onState: () => {}, onView: () => {}, onPerson: (p) => people.push(p),
    });
    const first = sockets[0] as FakeSocket;
    first.onopen?.();
    first.deliver(STREAM_CONTROL, CONTROL_KIND.WELCOME, v1.Welcome.encode({ chosenGeneration: 1, personId: 'u-2' }).finish());
    expect(people).toEqual(['u-2']);
    first.onclose?.();
    await new Promise((r) => setTimeout(r, 5));
    const second = sockets[1] as FakeSocket;
    second.onopen?.();
    second.deliver(STREAM_EVENTS, EVENT_KIND.SNAPSHOT, v1.Snapshot.encode({ pos: 1 }).finish());
    expect(people).toEqual(['u-2', '']);
    live.close();
  });
});

describe('the person\'s own posts in Team chat (t-6367)', () => {
  const messages = [post('p-1', 'u-2', 1000), post('p-2', 'u-3', 2000)];

  it('after a reload, a post of the person the hub names is in "From me", says "You" and is not "To me"', () => {
    // A reload: this window wrote nothing yet; the hub's Welcome names u-2.
    setMyPersonId('u-2');
    expect(folder('from-me', messages)).toEqual(['p-1']);
    expect(folder('to-me', messages)).toEqual(['p-2']);
    expect(isOwnPost(messages[0]?.person)).toBe(true);
    expect(fromLabel(messages[0] as MessageModel)).toBe(t('team-chat-you'));
    expect(fromLabel(messages[1] as MessageModel)).toBe('Eda');
  });

  it('in a second window of another person, the first person\'s post is theirs, not this one\'s', () => {
    setMyPersonId('u-3');
    expect(folder('from-me', messages)).toEqual(['p-2']);
    expect(folder('to-me', messages)).toEqual(['p-1']);
    expect(fromLabel(messages[0] as MessageModel)).toBe('Deniz');
  });

  it('an older hub names nobody: only the posts this window wrote are its own', () => {
    setMyPersonId('');
    expect(folder('from-me', messages)).toEqual([]);
    markMine('p-1');
    expect(folder('from-me', messages)).toEqual(['p-1']);
    expect(folder('to-me', messages)).toEqual(['p-2']);
  });
});
