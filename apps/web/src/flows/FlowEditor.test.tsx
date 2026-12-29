// @vitest-environment jsdom
import { act, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, describe, expect, it } from 'vitest';
import { setLanguage } from '../i18n';
import { commandWords, FlowEditor, hasComment, wholeNumber } from './FlowEditor';
import { commandLine } from './flow';
import { writeFlow } from './flowWrite';
import { readFlow } from './flowRead';
import { LEAD_DEV_REVIEW_TOML } from './flowTemplate';

const enc = new TextEncoder();
// A branch whose two ways meet again (flowEdit.test.ts): `yes` and `no` can change places.
const FORK = `format = 1
name = "fork"

[[steps]]
id = "take"
kind = "take"
next = "c"

[[steps]]
id = "c"
kind = "check"
argv = ["true"]
next = "b"

[[steps]]
id = "b"
kind = "branch"
if_true = "yes"
if_false = "no"

[[steps]]
id = "yes"
kind = "message"
to = "leader"
text = "yes"
next = "end"

[[steps]]
id = "no"
kind = "message"
to = "person"
text = "no"
next = "end"

[[steps]]
id = "end"
kind = "move"
column = "doing"
next = "take"
`;
let host: HTMLDivElement;
let latest = '';
/** The editor as Set up holds it: the text is the state, read again on every change. */
function Holder({ start }: { start: string }) {
  const [text, setText] = useState(start);
  latest = text;
  const r = readFlow(enc.encode(text));
  return r.ok ? <FlowEditor flow={r.flow} text={text} onChange={setText} /> : <p data-unread="">{r.error.code}</p>;
}
const mount = (text = LEAD_DEV_REVIEW_TOML) => {
  host = document.createElement('div'); document.body.append(host);
  act(() => createRoot(host).render(<Holder start={text} />));
};
const q = <E extends Element = HTMLElement>(s: string) => document.querySelector<E>(s);
const qa = (s: string) => Array.from(document.querySelectorAll<HTMLElement>(s));
const click = (el: Element | null) => act(() => { (el as HTMLElement).click(); });
const choose = (el: HTMLSelectElement | null, value: string) => act(() => {
  Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, 'value')!.set!.call(el, value);
  el!.dispatchEvent(new Event('change', { bubbles: true }));
});
const type = (el: HTMLInputElement | null, value: string) => {
  act(() => {
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(el, value);
    el!.dispatchEvent(new Event('input', { bubbles: true }));
  });
  act(() => { el!.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true })); });
};
const order = () => qa('[data-flow-step]').map((li) => li.dataset.flowStep);
afterEach(() => { setLanguage('en'); host?.remove(); document.body.innerHTML = ''; });

describe('the flow editor (t-6175)', () => {
  it.each(['en', 'tr'])('describes a move that sets work aside without renaming the stored column (%s)', language => {
    setLanguage(language);
    const start = FORK.replace('column = "doing"', 'column = "blocked"');
    mount(start);
    click(q('[data-flow-edit-step="5"]'));
    const word = language === 'tr' ? 'Kenara ayır' : 'Set it aside';
    expect(q('[data-flow-edit-step="5"]')?.textContent).toContain(word);
    expect(q('[data-flow-edit-field="column"] option[value="blocked"]')?.textContent).toBe(word);
    expect(latest).toBe(start);
  });

  it('requires text editing before an oversized visual rewrite and preserves the original', () => {
    const compact = ['format=1', 'name="a"', '[[steps]]', 'id="t"', 'kind="take"', 'next="m0"',
      ...Array.from({ length: 60 }, (_, i) => ['[[steps]]', `id="m${i}"`, 'kind="message"', 'to="person"', `text="${'é'.repeat(512)}"`, `next="${i === 59 ? 't' : `m${i + 1}`}"`]).flat(), ''].join('\n');
    mount(compact);
    expect(q('[data-flow-edit-text-required]')).not.toBeNull();
    click(q('[data-flow-edit-step="1"]'));
    expect(q<HTMLTextAreaElement>('[data-flow-edit-field="text"]')!.disabled).toBe(true);
    expect(latest).toBe(compact);
  });

  it('opens a step’s details under its row and points a way elsewhere, written back as the text', () => {
    mount();
    expect(qa('[data-flow-step]')).toHaveLength(9);
    // The failed tests' loop is drawn in the left gutter.
    expect(qa('[data-flow-arc]').map((g) => g.dataset.flowArc)).toEqual(['4:if_false:1', '7:returned:1']);
    click(q('[data-flow-edit-step="4"]'));
    expect(q('[data-flow-edit-step="4"]')!.getAttribute('aria-expanded')).toBe('true');
    const failed = q('[data-flow-edit-way="if_false"]')!;
    expect(failed.querySelector<HTMLSelectElement>('[data-flow-edit-max]')!.value).toBe('3');
    expect(failed.querySelector<HTMLInputElement>('[data-flow-edit-field="note"]')!.value).toBe('The tests failed. Their output is below.');
    expect(failed.querySelector<HTMLInputElement>('[data-flow-edit-tail]')!.checked).toBe(true);
    // At most 5 times: the text says so, and the arc is the chosen step's.
    choose(failed.querySelector('[data-flow-edit-max]'), '5');
    expect(latest).toContain('if_false = { to = "give-developer", note = "The tests failed. Their output is below.", tail = true, max = 5 }');
    expect(q('[data-flow-arc="4:if_false:1"]')!.classList.contains('is-active')).toBe(true);
    // Every step is offered by number and sentence, a check with its command.
    expect([...q<HTMLSelectElement>('[data-flow-edit-way="if_true"] [data-flow-edit-goes]')!.options].map((o) => o.text)[3]).toBe('4 · Check: cargo test');
    // A forward way has no cap: none is offered.
    expect(q('[data-flow-edit-way="if_true"] [data-flow-edit-max]')).toBeNull();
  });

  it('snaps a change the reading refuses back, in the reading’s words', () => {
    mount();
    // Passed straight to the message would leave the reviewer's steps out.
    const before = latest;
    click(q('[data-flow-edit-step="4"]'));
    choose(q('[data-flow-edit-way="if_true"] [data-flow-edit-goes]'), '8');
    expect(q('[data-flow-edit-refused]')!.dataset.flowEditRefused).toBe('unreachable');
    expect(latest).toBe(before);
    // A check's next must be its branch.
    click(q('[data-flow-edit-step="3"]'));
    choose(q('[data-flow-edit-way="next"] [data-flow-edit-goes]'), '5');
    expect(latest).toBe(before);
    expect(q('[data-flow-edit-refused]')!.dataset.flowEditRefused).toBe('branch');
    expect(q('[role="alert"]')!.textContent).toMatch(/^Not changed: /);
    // A number that is not one is refused for its key; the next change that reads clears the line.
    type(q('[data-flow-edit-field="timeout_s"]'), 'ten');
    expect(q('[data-flow-edit-refused]')!.dataset.flowEditRefused).toBe('invalid');
    expect(latest).toBe(before);
    type(q('[data-flow-edit-field="timeout_s"]'), '120');
    expect(q('[data-flow-edit-refused]')).toBeNull();
    expect(latest).toContain('timeout_s = 120');
    // The command typed as one line, back to its words.
    type(q('[data-flow-edit-field="argv"]'), 'cargo test "-p agora core"');
    expect(latest).toContain('argv = ["cargo", "test", "-p agora core"]');
  });

  it('moves the chosen step with Alt+arrows or its buttons, and refuses a move that changes what the flow does', () => {
    mount();
    click(q('[data-flow-edit-step="5"]'));
    // give-reviewer above the branch would turn its passed way into a loop.
    act(() => { q('[data-flow-edit-step="5"]')!.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowUp', altKey: true, bubbles: true })); });
    expect(q('[data-flow-edit-refused]')!.dataset.flowEditRefused).toBe('edge');
    expect(order()[5]).toBe('give-reviewer');
    expect(q<HTMLButtonElement>('[data-flow-edit-up]')!.disabled).toBe(false);
    // A branch's two ways that meet again can change places, and the chosen step goes with the move.
    act(() => { host.remove(); });
    mount(FORK);
    click(q('[data-flow-edit-step="3"]'));
    click(q('[data-flow-edit-down]'));
    expect(q('[data-flow-edit-refused]')).toBeNull();
    expect(order()).toEqual(['take', 'c', 'b', 'no', 'yes', 'end']);
    expect(latest).toContain('if_true = "yes"\nif_false = "no"');
    expect(q('[data-flow-edit-step="4"]')!.getAttribute('aria-expanded')).toBe('true');
    act(() => { q('[data-flow-edit-step="4"]')!.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowUp', altKey: true, bubbles: true })); });
    expect(order()).toEqual(['take', 'c', 'b', 'yes', 'no', 'end']);
  });

  it('adds nothing a machine would not take, and removes a step with what led to it', () => {
    mount();
    click(q('[data-flow-edit-step="7"]'));
    // The Review step offers no "Go on?" question: a machine does not take one.
    expect(q('[data-flow-edit-details="review"] [data-flow-edit-field="for"]')).toBeNull();
    click(q('[data-flow-edit-remove]'));
    expect(order()).not.toContain('review');
    expect(latest).toContain('id = "wait-reviewer"\nkind = "wait"\nfor = "reported"\nnext = "tell-leader"');
  });

  it('adds a step after the chosen one, on its way on, and a check with the branch it needs', () => {
    mount();
    click(q('[data-flow-edit-step="5"]'));
    const add = () => click(q('[data-flow-edit-details] button[aria-haspopup=menu]'));
    const item = (text: string) => [...document.querySelectorAll('[role=menuitem]')].find((b) => b.textContent?.trim() === text) ?? null;
    add();
    click(item('Send a message'));
    expect(order()).toEqual(['take', 'give-developer', 'wait-developer', 'tests', 'tests-passed', 'give-reviewer', 'message', 'wait-reviewer', 'review', 'tell-leader']);
    expect(latest).toContain('id = "give-reviewer"\nkind = "give"\nslot = "reviewer"\nnext = "message"');
    expect(latest).toContain('id = "message"\nkind = "message"\nto = "leader"\ntext = "The flow reached this step."\nnext = "wait-reviewer"');
    // The new step is the chosen one, its details open.
    expect(q('[data-flow-edit-details]')!.dataset.flowEditDetails).toBe('message');
    add();
    click(item('Run a check (with pass/fail)'));
    expect(order().slice(6, 10)).toEqual(['message', 'check', 'branch', 'wait-reviewer']);
    expect(latest).toContain('id = "branch"\nkind = "branch"\nif_true = "wait-reviewer"\nif_false = "wait-reviewer"');
  });

  it('gives a wait its time limit with its way, and takes both away together', () => {
    mount();
    click(q('[data-flow-edit-step="2"]'));
    expect(q('[data-flow-edit-way="timeout"] [data-flow-edit-field="seconds"]')).toBeNull();
    choose(q('[data-flow-edit-way="timeout"] [data-flow-edit-goes]'), '8');
    expect(latest).toContain('seconds = 600\nnext = "tests"\ntimeout = "tell-leader"');
    // A skip forward is drawn on the right.
    expect(qa('[data-flow-arc]').map((g) => g.dataset.flowArc)).toEqual(['2:timeout:8', '4:if_false:1', '7:returned:1']);
    type(q('[data-flow-edit-way="timeout"] [data-flow-edit-field="seconds"]'), '90');
    expect(latest).toContain('seconds = 90');
    choose(q('[data-flow-edit-way="timeout"] [data-flow-edit-goes]'), '');
    expect(latest).not.toContain('seconds');
    expect(latest).not.toContain('timeout =');
  });

  it('asks before the first change to a text with comments, which a change does not keep', () => {
    mount(LEAD_DEV_REVIEW_TOML.replace('format = 1\n', 'format = 1\n# Ours, with a longer limit.\n'));
    expect(q('[data-flow-edit-comments]')).not.toBeNull();
    click(q('[data-flow-edit-step="3"]'));
    expect(q<HTMLInputElement>('[data-flow-edit-field="timeout_s"]')!.disabled).toBe(true);
    click(q('[data-flow-edit-anyway]'));
    expect(q('[data-flow-edit-comments]')).toBeNull();
    type(q('[data-flow-edit-field="timeout_s"]'), '900');
    expect(latest).toContain('timeout_s = 900');
    expect(latest).not.toContain('#');
  });

  it('labels wait given_back and ask returned default options accurately instead of Nothing else (t-6971)', () => {
    mount();
    click(q('[data-flow-edit-step="2"]'));
    const givenBackOption = q<HTMLSelectElement>('[data-flow-edit-way="given_back"] [data-flow-edit-goes]')!.options[0]!;
    expect(givenBackOption.textContent).toBe('set unreported work aside and notify the leader');
    const timeoutOption = q<HTMLSelectElement>('[data-flow-edit-way="timeout"] [data-flow-edit-goes]')!.options[0]!;
    expect(timeoutOption.textContent).toBe('Nothing else');
    click(q('[data-flow-edit-step="7"]'));
    const returnedOption = q<HTMLSelectElement>('[data-flow-edit-way="returned"] [data-flow-edit-goes]')!.options[0]!;
    expect(returnedOption.textContent).toBe('this task leaves the flow');
  });

  it('localizes role names in way target options, clarifies folder and Turkish wait labels (t-6972)', () => {
    setLanguage('tr');
    mount();
    click(q('[data-flow-edit-step="2"]'));
    expect(q('[data-flow-edit-details="wait-developer"]')!.textContent).toContain('Beklenecek durum');
    expect(q<HTMLSelectElement>('[data-flow-edit-field="for"]')!.options[0]!.textContent).toBe('Raporlanana kadar');
    const targetTexts = [...q<HTMLSelectElement>('[data-flow-edit-way="next"] [data-flow-edit-goes]')!.options].map((o) => o.textContent);
    expect(targetTexts.some((s) => s?.includes('Geliştirici'))).toBe(true);
    expect(targetTexts.some((s) => s?.includes('İnceleyen'))).toBe(true);
    expect(targetTexts.some((s) => s?.includes('Developer') || s?.includes('Reviewer'))).toBe(false);
    click(q('[data-flow-edit-step="3"]'));
    expect(q('[data-flow-edit-details="tests"]')!.textContent).toContain('Klasör (. = proje klasörü)');
  });
});

describe('dragging (t-6175 S3b)', () => {
  // jsdom lays nothing out: each row is 40 px tall, one under the other.
  const layOut = () => qa('[data-flow-step]').forEach((li, i) => {
    li.getBoundingClientRect = () => ({ top: i * 40, bottom: i * 40 + 40, height: 40, left: 0, right: 300, width: 300, x: 0, y: i * 40, toJSON: () => ({}) });
  });
  const pointer = (el: Element | null, type: string, clientY: number) => act(() => {
    el!.dispatchEvent(new MouseEvent(type, { bubbles: true, cancelable: true, button: 0, clientY }));
  });

  it('drops a row by its grip where the line shows, and refuses a drop that changes what the flow does', () => {
    mount(FORK);
    layOut();
    // `yes` (row 3) below `no` (row 4): the line shows after `no`, and the drop moves it.
    const grip = q('[data-flow-edit-grip="3"]');
    pointer(grip, 'pointerdown', 140);
    pointer(grip, 'pointermove', 185);
    expect(q('[data-flow-step="yes"]')!.classList.contains('is-dragged')).toBe(true);
    expect(q('[data-flow-step="end"]')!.classList.contains('is-drop-before')).toBe(true);
    pointer(grip, 'pointerup', 185);
    expect(order()).toEqual(['take', 'c', 'b', 'no', 'yes', 'end']);
    expect(document.querySelector('.is-dragged, .is-drop-before, .is-drop-after')).toBeNull();
    // `end` above the branch would turn the ways that lead to it into loops.
    layOut();
    const end = q('[data-flow-edit-grip="5"]');
    pointer(end, 'pointerdown', 220);
    pointer(end, 'pointermove', 10);
    expect(q('[data-flow-step="take"]')!.classList.contains('is-drop-before')).toBe(true);
    pointer(end, 'pointerup', 10);
    expect(order()).toEqual(['take', 'c', 'b', 'no', 'yes', 'end']);
    expect(q('[data-flow-edit-refused]')!.dataset.flowEditRefused).toBe('edge');
    const refusedText = q('[data-flow-edit-refused]')!.textContent ?? '';
    expect(refusedText).toMatch(/Step \d+/);
    expect(refusedText).not.toContain('if_true');
    expect(refusedText).not.toContain('if_false');
  });

  it('points a way at the step its end is dropped on', () => {
    mount();
    click(q('[data-flow-edit-step="2"]'));
    layOut();
    // The wait's given-back way, dragged onto step 2 (Give it to Developer): a loop, drawn with its cap.
    const end = q('[data-flow-edit-end="given_back"]');
    pointer(end, 'pointerdown', 100);
    pointer(end, 'pointermove', 55);
    expect(q('[data-flow-step="give-developer"]')!.classList.contains('is-drop-target')).toBe(true);
    pointer(end, 'pointerup', 55);
    expect(latest).toContain('for = "reported"\nnext = "tests"\ngiven_back = "give-developer"');
    expect(qa('[data-flow-arc]').map((g) => g.dataset.flowArc)).toContain('2:given_back:1');
    expect(q('.is-drop-target')).toBeNull();
  });
});

describe('the editor’s small readings', () => {
  it('keeps every command word when another argument is appended in the editor', () => {
    const r = readFlow(enc.encode(LEAD_DEV_REVIEW_TOML));
    if (!r.ok) throw new Error('fixture');
    const check = r.flow.steps.find((s) => s.kind === 'check')!;
    if (check.kind !== 'check') throw new Error('check fixture');
    const argv = ['python', '-c', 'print("first")\n\tprint("second")\r', '', 'C:\\work\\file', '\\', '"head', 'Türkçe ıİşğöçü', '🙂'];
    check.argv = argv;
    mount(writeFlow(r.flow));
    click(q('[data-flow-edit-step="3"]'));
    const field = q<HTMLInputElement>('[data-flow-edit-field="argv"]')!;
    type(field, `${field.value} --verbose`);
    const changed = readFlow(enc.encode(latest));
    expect(changed.ok).toBe(true);
    if (!changed.ok) return;
    expect(changed.flow.steps[3]).toMatchObject({ argv: [...argv, '--verbose'] });
    expect(q<HTMLInputElement>('[data-flow-edit-field="argv"]')!.value).toBe(commandLine([...argv, '--verbose']));
  });

  it('round trips generated argv with controls, quotes, Unicode and backslashes', () => {
    const alphabet = Array.from({ length: 127 }, (_, i) => String.fromCharCode(i + 1)).concat(['é', '漢', '🙂', '\u0085', '\u2028', '\u2029', '\u00a0']);
    let seed = 169;
    const next = () => { seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0; return seed; };
    for (let n = 0; n < 512; n++) {
      const argv = ['tool', '', '\\', '"head', 'Türkçe ıİşğöçü', '🙂', ...Array.from({ length: next() % 16 }, () => Array.from({ length: next() % 48 }, () => alphabet[next() % alphabet.length]!).join(''))];
      expect(commandWords(commandLine(argv)), `argv sample ${n}`).toEqual(argv);
    }
  });

  it('refuses incomplete or ambiguous quoting without changing the saved command', () => {
    mount();
    click(q('[data-flow-edit-step="3"]'));
    const before = latest;
    for (const line of ['cargo "unfinished', 'cargo "bad\\q"', 'cargo "a"b']) {
      type(q('[data-flow-edit-field="argv"]'), line);
      expect(latest).toBe(before);
      expect(q('[data-flow-edit-refused]')!.dataset.flowEditRefused).toBe('invalid');
    }
  });

  it('finds a comment only outside strings', () => {
    expect(hasComment(LEAD_DEV_REVIEW_TOML)).toBe(false);
    expect(hasComment('name = "a # b"\n')).toBe(false);
    expect(hasComment("name = 'a # b'\n")).toBe(false);
    expect(hasComment('text = """\nno # here\n"""\n')).toBe(false);
    expect(hasComment('name = "a \\" # b"\n')).toBe(false);
    expect(hasComment('name = "a" # b\n')).toBe(true);
    expect(hasComment('# top\nformat = 1\n')).toBe(true);
  });

  it('splits a command at spaces, a quoted word kept whole', () => {
    expect(commandWords('cargo  test')).toEqual(['cargo', 'test']);
    expect(commandWords('sh -c "echo \\"hi\\" there"')).toEqual(['sh', '-c', 'echo "hi" there']);
    expect(commandWords('')).toEqual([]);
  });

  it('reads a whole number, an empty field, or neither', () => {
    expect(wholeNumber(' 42 ')).toBe(42);
    expect(wholeNumber('')).toBeUndefined();
    expect(wholeNumber('4.5')).toBeNull();
    expect(wholeNumber('-1')).toBeNull();
  });
});
