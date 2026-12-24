// t-3728: keys a machine refused for want of the owner's OK wait in the order typed, and are typed once on Allow.
import { describe, expect, it } from 'vitest';
import { MAX_HELD_BYTES, TypingHold } from './typingHold';

const enc = (s: string) => new TextEncoder().encode(s);
const dec = (b: Uint8Array) => new TextDecoder().decode(b);

// A machine that refuses every key sent before `granted`, answering in the order the keys were sent, when `answer()` runs.
function machine() {
  const m = { granted: false, typed: [] as string[], waiting: [] as (() => void)[], sent: 0 };
  const send = (bytes: Uint8Array, answered: (refused: boolean) => void) => {
    m.sent++;
    const ok = m.granted;
    m.waiting.push(() => { if (ok) m.typed.push(dec(bytes)); answered(!ok); });
  };
  const answer = () => { while (m.waiting.length) m.waiting.shift()?.(); };
  return { m, send, answer };
}

describe('the typing hold', () => {
  it('holds every refused key and the keys typed after, and types them in order on Allow', () => {
    const { m, send, answer } = machine();
    const h = new TypingHold(send);
    h.type(enc('h'));
    h.type(enc('e'));
    answer(); // both refused
    expect(h.state()).toEqual({ holding: true, held: 2, cut: false, answering: false });
    h.type(enc('l'));
    h.type(enc('l'));
    h.type(enc('o'));
    // Held keys are not sent while the question shows: the machine would refuse each.
    expect(m.sent).toBe(2);
    expect(h.state().held).toBe(5);
    m.granted = true;
    h.release();
    answer();
    expect(m.typed.join('')).toBe('hello');
    expect(h.state()).toEqual({ holding: false, held: 0, cut: false, answering: false });
  });

  it('a refusal that arrives after a key typed since still goes before it', () => {
    const { m, send, answer } = machine();
    const h = new TypingHold(send);
    h.type(enc('a'));
    h.type(enc('b'));
    // Only the first refusal has arrived when the person types c; b's comes after.
    m.waiting.shift()?.();
    h.type(enc('c'));
    answer();
    m.granted = true;
    h.release();
    answer();
    expect(m.typed.join('')).toBe('abc');
  });

  it('a key on its way when Allow is pressed and refused after it is typed then, once', () => {
    const { m, send, answer } = machine();
    const h = new TypingHold(send);
    h.type(enc('a'));
    h.type(enc('b')); // sent before the OK, its refusal still on the way
    m.waiting.shift()?.();
    m.granted = true;
    h.release(); // a goes now
    answer(); // b's refusal arrives after Allow: sent again, not held
    answer();
    expect(m.typed.join('')).toBe('ab');
    expect(h.state().holding).toBe(false);
  });

  it('Not now drops the held keys and a late refusal of one already sent; the next key asks again', () => {
    const { m, send, answer } = machine();
    const h = new TypingHold(send);
    h.type(enc('x'));
    h.type(enc('y'));
    m.waiting.shift()?.();
    h.drop();
    answer(); // y's refusal after Not now: dropped with the rest
    expect(h.state().holding).toBe(false);
    h.type(enc('z'));
    answer();
    expect(h.state()).toEqual({ holding: true, held: 1, cut: false, answering: false });
    expect(m.typed).toEqual([]);
  });

  it('a key sent again after Allow and refused again is not held again: no question in a loop', () => {
    const { m, send, answer } = machine();
    const h = new TypingHold(send);
    h.type(enc('q'));
    answer();
    h.release(); // the OK did not cover it: the machine still refuses
    answer();
    expect(h.state().holding).toBe(false);
    expect(m.sent).toBe(2);
  });

  it('keeps at most MAX_HELD_BYTES and says the rest was not kept', () => {
    const { send, answer } = machine();
    const h = new TypingHold(send);
    h.type(enc('a'));
    answer();
    h.type(new Uint8Array(MAX_HELD_BYTES));
    expect(h.state()).toEqual({ holding: true, held: 1, cut: true, answering: false });
  });

  it('after a cut, nothing typed from it on is kept: Allow never types a command without its middle (agora-ac F1)', () => {
    const { m, send, answer } = machine();
    const h = new TypingHold(send);
    h.type(enc('echo '));
    answer(); // refused: the hold starts
    h.type(new Uint8Array(MAX_HELD_BYTES).fill(0x41)); // a paste too big to keep
    h.type(enc('\r')); // Enter typed after it
    expect(h.state()).toEqual({ holding: true, held: 1, cut: true, answering: false });
    m.granted = true;
    h.release();
    answer();
    expect(m.typed).toEqual(['echo ']);
  });

  it('a late refusal that does not fit drops the later keys held before it arrived', () => {
    const { m, send, answer } = machine();
    const h = new TypingHold(send);
    h.type(enc('a'));
    h.type(new Uint8Array(MAX_HELD_BYTES).fill(0x41)); // on its way
    m.waiting.shift()?.(); // a refused: the hold starts
    h.type(enc('c')); // held
    answer(); // the paste's refusal arrives: it does not fit, so c, typed after it, goes too
    expect(h.state()).toEqual({ holding: true, held: 1, cut: true, answering: false });
    m.granted = true;
    h.release();
    answer();
    expect(m.typed).toEqual(['a']);
  });

  it('keeps an earlier refused key when a later paste filled the hold', () => {
    const { m, send, answer } = machine();
    const h = new TypingHold(send);
    h.type(enc('a'));
    h.type(enc('b'));
    m.waiting.shift()?.();
    h.type(new Uint8Array(MAX_HELD_BYTES - 1).fill(0x41));
    answer();
    expect(h.state()).toEqual({ holding: true, held: 2, cut: true, answering: false });
    m.granted = true;
    h.release();
    answer();
    expect(m.typed).toEqual(['a', 'b']);
  });

  it('a key typed after Allow waits for the refusals of keys sent before it, whatever order the machine answers in', () => {
    const { m, send } = machine();
    const h = new TypingHold(send);
    h.type(enc('a'));
    h.type(enc('b'));
    const [answerA, answerB] = [m.waiting.shift(), m.waiting.shift()];
    answerA?.(); // a refused: the hold starts; b is still on its way
    m.granted = true;
    h.release();
    h.type(enc('c')); // typed after Allow, before b's refusal: it must not overtake b
    expect(m.sent).toBe(2);
    answerB?.(); // b refused (sent before the OK): now a, b and c go, in order
    while (m.waiting.length) m.waiting.shift()?.();
    expect(m.typed.join('')).toBe('abc');
    h.type(enc('d'));
    while (m.waiting.length) m.waiting.shift()?.();
    expect(m.typed.join('')).toBe('abcd');
  });

  it('keys typed while Allow waits for an answer have a cap of their own, and keep a prefix (agora-ac n1)', () => {
    const { m, send } = machine();
    const h = new TypingHold(send);
    h.type(enc('a'));
    h.type(enc('b'));
    m.waiting.shift()?.(); // a refused; b's answer never comes for now
    m.granted = true;
    h.release();
    h.type(new Uint8Array(MAX_HELD_BYTES).fill(0x41)); // does not fit beside a: cut
    h.type(enc('z')); // typed after the cut: not kept either
    while (m.waiting.length) m.waiting.shift()?.();
    expect(m.typed).toEqual(['a', 'b']);
  });

  it('keeps the earlier key if a paste fills the hold while Allow waits for it', () => {
    const { m, send, answer } = machine();
    const h = new TypingHold(send);
    h.type(enc('a'));
    h.type(enc('b'));
    m.waiting.shift()?.();
    m.granted = true;
    h.release();
    h.type(new Uint8Array(MAX_HELD_BYTES - 1).fill(0x41));
    answer();
    expect(m.typed).toEqual(['a', 'b']);
  });

  it('Not now waits while the OK is being given', () => {
    const { send, answer } = machine();
    const h = new TypingHold(send);
    h.type(enc('a'));
    answer();
    h.answer(true);
    expect(h.state().answering).toBe(true);
    h.drop();
    expect(h.state()).toEqual({ holding: true, held: 1, cut: false, answering: true });
    h.answer(false);
    h.drop();
    expect(h.state().holding).toBe(false);
  });

  it('Try again sends the held keys in order and holds them again if they are still refused', () => {
    const { m, send, answer } = machine();
    const h = new TypingHold(send);
    h.type(enc('l'));
    answer();
    h.type(enc('s'));
    h.retry();
    answer(); // still refused: held again, in order
    expect(h.state()).toEqual({ holding: true, held: 2, cut: false, answering: false });
    m.granted = true; // allowed from another device
    h.retry();
    answer();
    expect(m.typed.join('')).toBe('ls');
    expect(h.state().holding).toBe(false);
  });

  it('a post-Allow cut from an overflowing pre-Allow refusal also drops later keys typed while Allow waits', () => {
    const sent: string[] = [];
    const waiting: ((refused: boolean) => void)[] = [];
    const send = (bytes: Uint8Array, answered: (refused: boolean) => void) => {
      sent.push(dec(bytes));
      waiting.push(answered);
    };
    const h = new TypingHold(send);
    h.type(enc('x'));
    h.type(new Uint8Array(MAX_HELD_BYTES).fill(0x41));
    h.type(enc('y'));
    waiting.shift()?.(true); // x refused: the hold starts; the big key and y are still on their way
    h.release();
    h.type(enc('c')); // typed after Allow while it drains, beside x
    waiting.shift()?.(true); // the big key is refused late: it and c (typed after it) do not fit and are dropped
    h.type(enc('d')); // typed after c was dropped: it must be dropped with c, not released in its place
    sent.length = 0;
    waiting.shift()?.(false); // y accepted: Allow releases what it kept
    expect(sent).toEqual(['x']);
  });

  it('tells its listeners only when what it shows changes', () => {
    const { send, answer } = machine();
    const h = new TypingHold(send);
    let heard = 0;
    const off = h.subscribe(() => heard++);
    h.type(enc('a'));
    expect(heard).toBe(0);
    answer();
    expect(heard).toBe(1);
    h.type(enc('b'));
    expect(heard).toBe(2);
    off();
    h.drop();
    expect(heard).toBe(2);
  });
});
