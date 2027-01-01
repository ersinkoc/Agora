// @vitest-environment jsdom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { languageReady, setLanguage, t } from '../i18n';
import { resetShortText } from '../net/quota';
import { SetupFlowButton } from './SetupFlowButton';
import { SetupFlowDialog } from './SetupFlow';
import { DEMO_TEAM, fixedFlowSource } from './flowDemo';
import { FLOW_TEMPLATES, LEAD_DEV_REVIEW_TOML } from './flowTemplate';
import type { FlowEnableRequest, FlowSource } from './flowSource';
import { commandLine, type FlowStep } from './flow';
import { readFlow } from './flowRead';
import { writeFlow } from './flowWrite';

const AT = new Date(2026, 11, 11, 14, 0).getTime();
let host: HTMLDivElement;
const mount = (source: FlowSource, current = source.flow('p')) => {
  host = document.createElement('div'); document.body.append(host);
  act(() => createRoot(host).render(<SetupFlowDialog source={source} flowKey="p" current={current} onClose={() => {}} />));
};
const q = <E extends Element = HTMLElement>(s: string) => document.querySelector<E>(s);
const setText = (el: HTMLTextAreaElement, value: string) => {
  const set = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')!.set!;
  act(() => { set.call(el, value); el.dispatchEvent(new Event('input', { bubbles: true })); });
};
const openConfirm = async (btn = q<HTMLButtonElement>('[data-flow-start]')!) => {
  await act(async () => { btn.click(); await new Promise((r) => setTimeout(r, 15)); });
};
afterEach(() => { setLanguage('en'); host?.remove(); document.body.innerHTML = ''; });

describe('Set up a flow (t-6005)', () => {
  it.each(['en', 'tr'])('names the overlapping take step as it is shown, without its internal id in %s', (language) => {
    setLanguage(language);
    const source = fixedFlowSource('p', AT), first = source.flow('p')!;
    const text = new TextEncoder().encode(LEAD_DEV_REVIEW_TOML.replace('id = "take"', 'id = "take-internal-id"').replaceAll('next = "take"', 'next = "take-internal-id"'));
    const r = readFlow(text);
    if (!r.ok) throw new Error('overlap fixture');
    const current = { ...first, flow: r.flow, text };
    mount({ ...source, manyOffered: () => true, flows: () => [current, { ...first, name: 'other', sha: 'cd'.repeat(32) }] }, current);
    const textShown = q('[data-flow-setup-reason]')?.textContent;
    expect(textShown).not.toContain('take-internal-id');
    expect(textShown).toContain(language === 'en' ? 'Take the next task' : 'Sıradaki');
  });

  it.each(['late team', 'set up again with pins', 'external flow change'])('does not ask to discard untouched choices after %s, but protects a personal change', async (scenario) => {
    const base = fixedFlowSource('p', AT), first = base.flow('p')!;
    let current = scenario === 'set up again with pins' ? { ...first, state: 'budget_spent' as const,
      specialists: { text: first.text!, pins: [{ slot: 'developer', id: 'dev', revision: '1', run: 'ab'.repeat(16) }] } } : first;
    let team = scenario === 'late team' ? { roles: [], agents: [] } : DEMO_TEAM;
    const source = { ...base, team: () => team, specialistsOffered: () => true };
    host = document.createElement('div'); document.body.append(host);
    const root = createRoot(host);
    const draw = () => act(() => root.render(<SetupFlowButton source={source} flowKey="p" current={current} label="Set up again" />));
    try {
      draw();
      await act(async () => q<HTMLButtonElement>('[data-flow-setup-open]')!.click());
      if (scenario === 'late team') team = DEMO_TEAM;
      if (scenario === 'external flow change') current = { ...first, sha: 'cd'.repeat(32), limits: { ...first.limits, tasks: 3 }, includeSkipPermissions: !first.includeSkipPermissions };
      draw();
      act(() => document.activeElement?.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })));
      expect(q('[data-danger]')).toBeNull();
      expect(q('[data-flow-setup]')).toBeNull();
      await act(async () => q<HTMLButtonElement>('[data-flow-setup-open]')!.click());
      act(() => q<HTMLInputElement>('[data-flow-skip]')!.click());
      act(() => document.activeElement?.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })));
      expect(q('[data-danger]')).not.toBeNull();
    } finally { act(() => root.unmount()); }
  });

  it.each(['another flow added', 'an ended flow set up again'])('names the one running flow that the statement ends (%s)', async (scenario) => {
    const base = fixedFlowSource('p', AT), running = { ...base.flow('p')!, name: 'night-run' };
    const team = { ...DEMO_TEAM, roles: DEMO_TEAM.roles.map((r) => (r.agent ? { ...r, agent: { ...r.agent, running: true } } : r)) };
    const ended = scenario === 'another flow added' ? undefined : { ...running, name: 'ended-run', sha: 'cd'.repeat(32), state: 'stopped' as const };
    host = document.createElement('div'); document.body.append(host);
    act(() => createRoot(host).render(<SetupFlowDialog flowKey="p" current={ended} onClose={() => {}}
      source={{ ...base, team: () => team, manyOffered: () => false, flow: () => running, flows: () => [running] }} />));
    expect(q('[data-flow-replace]')?.textContent).toBe(t('flow-setup-replaces', { name: 'night-run' }));
    await openConfirm();
    expect(q('[data-flow-sign-confirm]')?.textContent).toContain('night-run');
  });

  it('says that the preview could not be prepared, and signs nothing (t-15889)', async () => {
    const enable = vi.fn(async () => {});
    const team = { ...DEMO_TEAM, roles: DEMO_TEAM.roles.map((r) => (r.agent ? { ...r, agent: { ...r.agent, running: true } } : r)) };
    mount({ ...fixedFlowSource('p', AT), team: () => team, enable });
    const digest = vi.spyOn(crypto.subtle, 'digest').mockRejectedValue(new DOMException('no', 'OperationError'));
    try { await openConfirm(); } finally { digest.mockRestore(); }
    const alerts = [...document.querySelectorAll('[data-flow-setup] [role=alert]')].map((a) => a.textContent);
    expect(alerts).toContain('The preview couldn’t be prepared. Choose “Start flow” again.');
    expect(enable).not.toHaveBeenCalled();
  });

  it('closes without discarding choices after a part and skip choice are restored', () => {
    mount(fixedFlowSource('p', AT));
    const select = q<HTMLSelectElement>('[data-flow-part="developer"] select')!, original = select.value;
    for (const value of ['', original]) act(() => { select.value = value; select.dispatchEvent(new Event('change', { bubbles: true })); });
    act(() => { q<HTMLInputElement>('[data-flow-skip]')!.click(); });
    act(() => { q<HTMLInputElement>('[data-flow-skip]')!.click(); });
    act(() => [...document.querySelectorAll<HTMLButtonElement>('[data-flow-setup] button')].find((b) => b.textContent === 'Cancel')!.click());
    expect(q('[data-danger]')).toBeNull();
  });

  it.each(['part', 'tasks', 'steps', 'checks', 'hours', 'skip', 'placement'])('asks before losing a changed %s choice with unchanged text', (field) => {
    const source = fixedFlowSource('p', AT);
    mount({ ...source, manyOffered: () => true, flows: () => [source.flow('p')!] });
    if (field === 'skip') act(() => q<HTMLInputElement>('[data-flow-skip]')!.click());
    else if (field === 'placement') act(() => q<HTMLInputElement>('input[name="flow-place"][value="add"]')!.click());
    else {
      const select = q<HTMLSelectElement>(field === 'part' ? '[data-flow-part="developer"] select' : `[data-flow-limit="${field}"]`)!;
      const value = [...select.options].find((o) => o.value !== select.value)!.value;
      act(() => { select.value = value; select.dispatchEvent(new Event('change', { bubbles: true })); });
    }
    act(() => [...document.querySelectorAll<HTMLButtonElement>('[data-flow-setup] button')].find((b) => b.textContent === 'Cancel')!.click());
    expect(q('[data-danger]')).not.toBeNull();
  });

  it('keeps a compact flow in text editing before the first oversized visual rewrite', () => {
    const compact = ['format=1', 'name="a"', '[[steps]]', 'id="t"', 'kind="take"', 'next="m0"',
      ...Array.from({ length: 60 }, (_, i) => ['[[steps]]', `id="m${i}"`, 'kind="message"', 'to="person"', `text="${'é'.repeat(512)}"`, `next="${i === 59 ? 't' : `m${i + 1}`}"`]).flat(), ''].join('\n');
    const text = new TextEncoder().encode(compact), r = readFlow(text);
    if (!r.ok) throw new Error('compact fixture');
    const source = fixedFlowSource('p', AT);
    mount(source, { ...source.flow('p')!, name: 'a', flow: r.flow, text });
    expect(q('[data-flow-edit-text-required]')).not.toBeNull();
    expect(q('[data-flow-editor]')).toBeNull();
    act(() => q<HTMLButtonElement>('[data-flow-edit-text]')!.click());
    expect(q<HTMLTextAreaElement>('[data-flow-text]')!.value).toBe(compact);
  });

  it('shows and signs exactly the command words preserved by an unrelated editor change', async () => {
    const source = fixedFlowSource('p', AT), current = structuredClone(source.flow('p')!);
    const argv = ['python', '-c', 'print("first")\n\tprint("second")\r', '', 'C:\\work\\file', '\\', '"head', 'Türkçe ıİşğöçü', '🙂'];
    const check = current.flow!.steps[3]!;
    if (check.kind !== 'check') throw new Error('check fixture');
    check.argv = argv; current.text = new TextEncoder().encode(writeFlow(current.flow!));
    const enable = vi.fn(async (_key: string, _request: FlowEnableRequest) => {});
    const team = { ...DEMO_TEAM, roles: DEMO_TEAM.roles.map((r) => (r.agent ? { ...r, agent: { ...r.agent, running: true } } : r)) };
    mount({ ...source, team: () => team, enable }, current);
    act(() => q<HTMLButtonElement>('[data-flow-edit-step="3"]')!.click());
    const field = q<HTMLInputElement>('[data-flow-edit-field="argv"]')!;
    act(() => {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(field, `${field.value} --verbose`);
      field.dispatchEvent(new Event('input', { bubbles: true }));
    });
    act(() => field.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true })));
    await openConfirm();
    expect(q('[data-flow-sign-check="4"]')!.textContent).toContain(commandLine([...argv, '--verbose']));
    expect(enable).not.toHaveBeenCalled();
    await act(async () => q<HTMLButtonElement>('[data-flow-sign-go]')!.click());
    expect(enable).toHaveBeenCalledTimes(1);
    const r = readFlow(enable.mock.calls[0]![1].text);
    expect(r.ok).toBe(true);
    if (r.ok) expect(r.flow.steps[3]).toMatchObject({ argv: [...argv, '--verbose'] });
  });

  it('draws the template, warns it replaces the flow in force, and keeps Start off while a part runs nobody', () => {
    mount(fixedFlowSource('p', AT));
    expect(q('[data-flow-replace]')?.textContent).toContain('lead-dev-review');
    expect(document.querySelectorAll('[data-flow-step]')).toHaveLength(9);
    expect(document.querySelectorAll('[data-flow-part]')).toHaveLength(2);
    // The reviewer's agent is stopped in the demo team: Start / Choose another, and the reason beside Start flow.
    const reviewer = q('[data-flow-part="reviewer"]')!;
    expect(reviewer.textContent).toContain('not running');
    expect(reviewer.querySelector('[data-flow-part-other]')).not.toBeNull();
    expect(q('[data-flow-setup-reason]')?.textContent).toBe('Reviewer has no running agent');
    expect(q<HTMLButtonElement>('[data-flow-start]')!.disabled).toBe(true);
    expect(document.querySelectorAll('[data-flow-machine]')).toHaveLength(3);
  });

  it('loads the editor when the owner opens setup', async () => {
    host = document.createElement('div');
    document.body.append(host);
    const root = createRoot(host);
    act(() => root.render(<SetupFlowButton source={fixedFlowSource('p', AT)} flowKey="p" label="Start" />));
    expect(q('[data-flow-setup]')).toBeNull();
    const opener = q<HTMLButtonElement>('[data-flow-setup-open]')!;
    opener.focus();
    await act(async () => { opener.click(); });
    expect(q('[data-flow-setup]')).not.toBeNull();
    act(() => document.activeElement?.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })));
    expect(q('[data-flow-setup]')).toBeNull();
    await vi.waitFor(() => expect(document.activeElement).toBe(opener));
    act(() => root.unmount());
  });

  it('closes without asking after browsing an unedited template', async () => {
    host = document.createElement('div');
    document.body.append(host);
    const root = createRoot(host);
    try {
      act(() => root.render(<SetupFlowButton source={fixedFlowSource('p', AT)} flowKey="p" label="Start" />));
      await act(async () => { q<HTMLButtonElement>('[data-flow-setup-open]')!.click(); });
      act(() => q<HTMLButtonElement>('[data-flow-template="dev-review"]')!.click());
      act(() => { document.activeElement?.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })); });
      expect(q('[data-danger]')).toBeNull();
      expect(q('[data-flow-setup]')).toBeNull();
    } finally { act(() => root.unmount()); }
  });

  it('asks before Escape discards changed text, keeps editing on a second Escape and closes directly after undo', async () => {
    host = document.createElement('div');
    document.body.append(host);
    const root = createRoot(host);
    const escape = () => act(() => { document.activeElement?.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })); });
    try {
      act(() => root.render(<SetupFlowButton source={fixedFlowSource('p', AT)} flowKey="p" label="Start" />));
      await act(async () => { q<HTMLButtonElement>('[data-flow-setup-open]')!.click(); });
      act(() => q<HTMLButtonElement>('[data-flow-edit-text]')!.click());
      const field = q<HTMLTextAreaElement>('[data-flow-text]')!;
      const original = field.value;
      field.focus();
      setText(field, original + '# unfinished');
      escape();
      const keep = q<HTMLButtonElement>('[data-danger] button');
      expect(keep?.textContent).toBe('Keep editing');
      await vi.waitFor(() => expect(document.activeElement).toBe(keep));
      escape();
      expect(q('[data-danger]')).toBeNull();
      await vi.waitFor(() => expect(document.activeElement).toBe(field));
      expect(field.value).toBe(original + '# unfinished');
      setText(field, original);
      escape();
      expect(q('[data-flow-setup]')).toBeNull();
      expect(q('[data-danger]')).toBeNull();
    } finally { act(() => root.unmount()); }
  });

  it('selects the running identity even if a retired agent with the same name is listed first', () => {
    const old = { node: 'n', agent: 'dev', name: 'Dev', machine: 'Studio', firstRun: '01'.repeat(16), running: false };
    const live = { ...old, firstRun: '02'.repeat(16), running: true };
    mount({ ...fixedFlowSource('p', AT), team: () => ({ roles: [], agents: [old, live] }) });
    const part = q('[data-flow-part="developer"]')!;
    const select = part.querySelector('select')!;
    const options = select.querySelectorAll<HTMLOptionElement>('optgroup:last-child option');
    expect(options[0]!.value).not.toBe(options[1]!.value);
    act(() => { select.value = options[1]!.value; select.dispatchEvent(new Event('change', { bubbles: true })); });
    expect(part.querySelector('[data-flow-part-running="1"]')).not.toBeNull();
  });

  it('requires a new confirmation after the reviewed team changes', async () => {
    const enable = vi.fn(async () => {});
    const team = { ...DEMO_TEAM, version: '4', roles: DEMO_TEAM.roles.map(r =>
      r.agent ? { ...r, agent: { ...r.agent, running: true } } : r) };
    mount({ ...fixedFlowSource('p', AT), team: () => team, enable });
    await openConfirm();
    team.version = '5';
    await act(async () => q<HTMLButtonElement>('[data-flow-sign-go]')!.click());
    expect(enable).not.toHaveBeenCalled();
    expect(q('[data-flow-sign-confirm]')).toBeNull();
  });

  it('starts a new flow with editable Turkish messages and sends exactly the edited text', async () => {
    setLanguage('tr');
    await languageReady();
    const enable = vi.fn(async (_p: string, _r: FlowEnableRequest) => {});
    const team = { ...DEMO_TEAM, roles: DEMO_TEAM.roles.map((r) => r.agent ? { ...r, agent: { ...r.agent, running: true } } : r) };
    mount({ ...fixedFlowSource('p', AT), flow: () => undefined, team: () => team, enable });
    act(() => q<HTMLButtonElement>('[data-flow-edit-text]')!.click());
    const input = q<HTMLTextAreaElement>('[data-flow-text]')!;
    expect(input.value).toContain('Testler başarısız oldu. Çıktı aşağıda.');
    expect(input.value).toContain('Bir görev incelemeden geçti.');
    const edited = input.value.replace('Bir görev incelemeden geçti.', 'İnceleme tamam.');
    setText(input, edited);
    await openConfirm();
    await act(async () => q<HTMLButtonElement>('[data-flow-sign-go]')!.click());
    expect(new TextDecoder().decode(enable.mock.calls[0]![1].text)).toBe(edited);
  });

  it('offers the other templates in Turkish without treating the first draft as an edit', async () => {
    setLanguage('tr');
    await languageReady();
    mount(fixedFlowSource('p', AT));
    act(() => q<HTMLButtonElement>('[data-flow-template="timed-dev-review"]')!.click());
    expect(q('[data-flow-reset-confirm]')).toBeNull();
    act(() => q<HTMLButtonElement>('[data-flow-edit-text]')!.click());
    expect(q<HTMLTextAreaElement>('[data-flow-text]')!.value).toContain('Bir görev iki saattir sürüyor');
  });

  it('keeps an existing English flow byte for byte in a Turkish window', async () => {
    setLanguage('tr');
    await languageReady();
    const source = fixedFlowSource('p', AT);
    mount(source, { ...source.flow('p')!, text: new TextEncoder().encode(LEAD_DEV_REVIEW_TOML) });
    act(() => q<HTMLButtonElement>('[data-flow-edit-text]')!.click());
    expect(q<HTMLTextAreaElement>('[data-flow-text]')!.value).toBe(LEAD_DEV_REVIEW_TOML);
  });

  // F518992: Change… starts from the flow in force, its own signed text, not from a template.
  it('starts Change from the flow in force, so the same bytes can be signed again', async () => {
    const other = FLOW_TEMPLATES.find((tpl) => tpl.name !== 'lead-dev-review')!;
    const source = { ...fixedFlowSource('p', AT), team: () => ({ ...DEMO_TEAM, roles: DEMO_TEAM.roles.map((r) => (r.agent ? { ...r, agent: { ...r.agent, running: true } } : r)) }) };
    const demo = source.flow('p')!;
    const text = new TextEncoder().encode(other.text);
    const read = (await import('./flowRead')).readFlow(text);
    if (!read.ok) throw new Error('template');
    mount(source, { ...demo, name: read.flow.name, sha: 'ab'.repeat(32), flow: read.flow, text });
    expect(document.querySelectorAll('[data-flow-step]')).toHaveLength(read.flow.steps.length);
    await openConfirm();
    const digest = new Uint8Array(await crypto.subtle.digest('SHA-256', text));
    const sha8 = Array.from(digest, (x) => x.toString(16).padStart(2, '0')).join('').slice(0, 8);
    // The card reads the hash on its own time; on a busy machine it comes after the test's.
    await vi.waitFor(() => act(async () => expect(q('[data-flow-sign-identity]')?.textContent).toContain(`${read.flow.name} (${sha8})`)));
  });

  // t-13563: another window of the owner enables a change while this dialog is open: one line says so, the person's own text stays, the
  // confirmation says it too, and Start again takes the current flow only when asked.
  it('says a flow changed in another window, keeps the text typed here, and starts again from the current flow only on request', async () => {
    const source = { ...fixedFlowSource('p', AT), team: () => ({ ...DEMO_TEAM, roles: DEMO_TEAM.roles.map((r) => (r.agent ? { ...r, agent: { ...r.agent, running: true } } : r)) }) };
    const a = source.flow('p')!;
    const aText = new TextEncoder().encode(LEAD_DEV_REVIEW_TOML);
    const other = FLOW_TEMPLATES.find((tpl) => tpl.name !== 'lead-dev-review')!;
    const read = (await import('./flowRead')).readFlow(new TextEncoder().encode(other.text));
    if (!read.ok) throw new Error('template');
    const b = { ...a, name: read.flow.name, sha: 'cd'.repeat(32), flow: read.flow, text: new TextEncoder().encode(other.text),
      limits: { tasks: 3, stepsPerTask: 50, checksPerHour: 20 }, includeSkipPermissions: false };
    host = document.createElement('div'); document.body.append(host);
    const root = createRoot(host);
    const render = (current: typeof a) => act(() => root.render(<SetupFlowDialog source={source} flowKey="p" current={current} onClose={() => {}} />));
    render({ ...a, text: aText, limits: { tasks: 10, stepsPerTask: 50, checksPerHour: 20 }, includeSkipPermissions: true });
    expect(q('[data-flow-changed-elsewhere]')).toBeNull();
    const steps = document.querySelectorAll('[data-flow-step]').length;
    render(b);
    expect(q('[data-flow-changed-elsewhere]')?.textContent).toContain('This flow was changed after you opened Set up.');
    expect(document.querySelectorAll('[data-flow-step]')).toHaveLength(steps);
    await openConfirm();
    expect(q('[data-flow-sign-changed-elsewhere]')?.textContent).toContain('this replaces that change');
    act(() => q<HTMLButtonElement>('[data-flow-sign-cancel]')!.click());
    act(() => q<HTMLButtonElement>('[data-flow-start-again]')!.click());
    expect(document.querySelectorAll('[data-flow-step]')).toHaveLength(read.flow.steps.length);
    expect(q('[data-flow-changed-elsewhere]')).toBeNull();
    // Its limits and skip choice came along: what the other window took back is not signed again unseen.
    await openConfirm();
    expect(q('[data-flow-sign-limits]')!.textContent).toContain('3 tasks');
    expect(q('[data-flow-sign-skip="off"]')).not.toBeNull();
    expect(q('[data-flow-sign-changed-elsewhere]')).toBeNull();
    act(() => q<HTMLButtonElement>('[data-flow-sign-cancel]')!.click());
    // A window without the current flow's text says the change, with no button to start again from it.
    const { text: _t, ...noText } = b;
    render({ ...noText, sha: 'ef'.repeat(32) });
    expect(q('[data-flow-changed-elsewhere]')).not.toBeNull();
    expect(q('[data-flow-start-again]')).toBeNull();
    act(() => root.unmount());
  });

  it('says no change of another window for its own signing, nor for a first flow enabled elsewhere (t-13563)', async () => {
    const enable = vi.fn(() => new Promise<void>(() => {}));
    const source = { ...fixedFlowSource('p', AT), enable, team: () => ({ ...DEMO_TEAM, roles: DEMO_TEAM.roles.map((r) => (r.agent ? { ...r, agent: { ...r.agent, running: true } } : r)) }) };
    const a = source.flow('p')!;
    host = document.createElement('div'); document.body.append(host);
    const root = createRoot(host);
    const render = (current: typeof a | undefined) => act(() => root.render(<SetupFlowDialog source={source} flowKey="p" current={current} onClose={() => {}} />));
    // This window signs; its own flow comes back as the current one before the enable answers.
    render(a);
    await openConfirm();
    await act(async () => { q<HTMLButtonElement>('[data-flow-sign-go]')!.click(); await new Promise((r) => setTimeout(r, 15)); });
    expect(enable).toHaveBeenCalledTimes(1);
    render({ ...a, sha: 'ee'.repeat(32) });
    expect(q('[data-flow-changed-elsewhere]')).toBeNull();
    act(() => root.unmount());
    // Opened with no flow in force, another window enables the first one: "This replaces …" says it, not a "changed" line.
    host = document.createElement('div'); document.body.append(host);
    const second = createRoot(host);
    act(() => second.render(<SetupFlowDialog source={source} flowKey="p" current={undefined} onClose={() => {}} />));
    act(() => second.render(<SetupFlowDialog source={source} flowKey="p" current={a} onClose={() => {}} />));
    expect(q('[data-flow-changed-elsewhere]')).toBeNull();
    expect(q('[data-flow-replace]')).not.toBeNull();
    act(() => second.unmount());
  });

  it('asks for a separate same-bytes confirmation with full signing summary before signing (t-6976)', async () => {
    const enable = vi.fn(async (_p: string, _r: FlowEnableRequest) => {});
    const team = {
      ...DEMO_TEAM,
      roles: [
        ...DEMO_TEAM.roles.map((r) => (r.agent ? { ...r, agent: { ...r.agent, running: true } } : r)),
        { role: 'developer' as const, agent: { name: 'stopped-dev', machine: 'Build server', running: false } },
      ],
    };
    mount({ ...fixedFlowSource('p', AT), team: () => team, enable });
    // Tick skip-permissions to verify it appears in the signing summary.
    act(() => q<HTMLInputElement>('[data-flow-skip]')!.click());
    const start = q<HTMLButtonElement>('[data-flow-start]')!;
    expect(start.disabled).toBe(false);
    await openConfirm(start);
    // First click opens the separate signing confirmation and does not sign yet.
    expect(enable).not.toHaveBeenCalled();
    // Setup inputs are locked while confirmation is open.
    expect(q<HTMLButtonElement>('[data-flow-start]')!.disabled).toBe(true);
    const confirm = q('[data-flow-sign-confirm]')!;
    expect(confirm).not.toBeNull();
    // Identity: device name, project, flow name, and exact first 8 hex of SHA-256 of the signed bytes.
    const digest = new Uint8Array(await crypto.subtle.digest('SHA-256', new TextEncoder().encode(LEAD_DEV_REVIEW_TOML)));
    const sha8 = Array.from(digest, (x) => x.toString(16).padStart(2, '0')).join('').slice(0, 8);
    const idLine = q('[data-flow-sign-identity]')!.textContent!;
    expect(idLine).toContain('this Mac');
    expect(idLine).toContain('project p');
    expect(idLine).toContain(`lead-dev-review (${sha8})`);
    // Replaces: name + state + remaining time + stay note without repeating "This replaces".
    const replacesText = q('[data-flow-sign-replaces]')!.textContent!;
    expect(replacesText).toContain('lead-dev-review (Running, 3 h left');
    expect(replacesText).toContain('Tasks it already gave stay with their agents.');
    expect(replacesText).not.toContain('This replaces lead-dev-review');
    // Take filter shown in confirmation (t-6979).
    expect(q('[data-flow-sign-take="1"]')!.textContent).toContain('Step 1: To do, labelled “flow”');
    // Checks: exact argv, dir, timeout_s, clean env, exit 0 rule, step, and true execution context.
    expect(q('[data-flow-sign-check="4"]')!.textContent).toContain('cargo test');
    expect(q('[data-flow-sign-check="4"]')!.textContent).toContain('folder .');
    expect(q('[data-flow-sign-check="4"]')!.textContent).toContain('600 s');
    expect(q('[data-flow-sign-check="4"]')!.textContent).toContain('clean environment (PATH, HOME)');
    expect(q('[data-flow-sign-check="4"]')!.textContent).toContain('passes at exit 0');
    expect(q('[data-flow-sign-check-context]')!.textContent).toContain('with the agent’s confinement if it has one');
    expect(q('[data-flow-sign-check-context]')!.textContent).toContain('without asking for your OK');
    // Signed fixed messages and back-edge notes.
    expect(q('[data-flow-sign-message="9"]')!.textContent).toContain('A task passed its review.');
    expect(q('[data-flow-sign-note="5:2"]')!.textContent).toContain('The tests failed. Their output is below.');
    expect(q('[data-flow-sign-note="5:2"]')!.textContent).toContain('check output');
    // All machines listed with their choices (including off).
    const machinesText = q('[data-flow-sign-machines]')!.textContent!;
    expect(machinesText).toContain('Laptop');
    expect(machinesText).toContain('Windows PC');
    expect(machinesText).toContain('Build server');
    expect(q('[data-flow-sign-machine="off"]')).not.toBeNull();
    // Parts show both running and not-running holders without repeating "Developer: Developer (" + skip-permissions wording.
    const devConfirm = q('[data-flow-sign-part="developer"]')!.textContent!;
    expect(devConfirm).toContain('codex-2 on Windows PC — running');
    expect(devConfirm).toContain('stopped-dev on Build server — not running');
    expect(devConfirm).not.toContain('Developer: Developer');
    expect(q('[data-flow-sign-skip="on"]')!.textContent).toContain('Agents that act without asking may be given work.');
    // Autonomous actions + reopen on board without Review + cannot accept Review.
    expect(q('[data-flow-sign-actions]')!.textContent).toContain('reopen a card its own run gave');
    expect(q('[data-flow-sign-actions]')!.textContent).toContain('cannot accept a Review');
    // Limits as numbers + expiry clock time from the exact signed issuedAtMs/expiresAtMs.
    expect(q('[data-flow-sign-limits]')!.textContent).toContain('10 tasks');
    expect(q('[data-flow-sign-limits]')!.textContent).toContain('50 steps a task');
    expect(q('[data-flow-sign-limits]')!.textContent).toContain('20 checks an hour');
    expect(q('[data-flow-sign-limits]')!.textContent).toContain(resetShortText(AT + 4 * 3_600_000, AT));
    // How to stop + work already given stays.
    expect(q('[data-flow-sign-stop]')!.textContent).toContain('Work already given stays with its agents.');
    // Cancelling closes the confirmation without signing.
    act(() => q<HTMLButtonElement>('[data-flow-sign-cancel]')!.click());
    expect(q('[data-flow-sign-confirm]')).toBeNull();
    expect(enable).not.toHaveBeenCalled();
    // Second click on Sign and start signs the exact frozen bytes and frozen issuedAtMs.
    await openConfirm(start);
    await act(async () => q<HTMLButtonElement>('[data-flow-sign-go]')!.click());
    const [projectId, request] = enable.mock.calls[0]!;
    expect(projectId).toBe('p');
    expect(new TextDecoder().decode(request.text)).toBe(LEAD_DEV_REVIEW_TOML);
    expect(request.bindings).toEqual([{ slot: 'developer', role: 'developer' }, { slot: 'reviewer', role: 'reviewer' }]);
    expect(request).toMatchObject({ name: 'lead-dev-review', hours: 4, issuedAtMs: AT, includeSkipPermissions: true, limits: { tasks: 10, stepsPerTask: 50, checksPerHour: 20 } });
  });

  it('prevents double-signing on rapid double click and shows custom check env names and metric rule (t-6976)', async () => {
    let resolveEnable!: () => void;
    const enable = vi.fn(() => new Promise<void>((res) => { resolveEnable = res; }));
    const team = { ...DEMO_TEAM, roles: DEMO_TEAM.roles.map((r) => (r.agent ? { ...r, agent: { ...r.agent, running: true } } : r)) };
    mount({ ...fixedFlowSource('p', AT), team: () => team, enable });
    act(() => q<HTMLButtonElement>('[data-flow-edit-text]')!.click());
    const withEnvMetric = LEAD_DEV_REVIEW_TOML.replace(
      'argv = ["cargo", "test"]',
      'argv = ["cargo", "test"]\nenv = { CI = "1", RUST_BACKTRACE = "1" }\nmetric = { after = "coverage", at_least = 80 }',
    );
    setText(q<HTMLTextAreaElement>('[data-flow-text]')!, withEnvMetric);
    await openConfirm();
    const checkText = q('[data-flow-sign-check="4"]')!.textContent!;
    expect(checkText).toContain('env: CI=1, RUST_BACKTRACE=1');
    expect(checkText).toContain('coverage');
    expect(checkText).toContain('80');
    const go = q<HTMLButtonElement>('[data-flow-sign-go]')!;
    // Two rapid clicks in the same tick must call enable only once.
    act(() => { go.click(); go.click(); });
    expect(enable).toHaveBeenCalledTimes(1);
    await act(async () => { resolveEnable(); });
  });

  it('keeps Start off and names the step when a flow gives the task after you accept it (t-17137)', () => {
    const team = { ...DEMO_TEAM, roles: DEMO_TEAM.roles.map((r) => (r.agent ? { ...r, agent: { ...r.agent, running: true } } : r)) };
    const enable = vi.fn(async () => undefined);
    mount({ ...fixedFlowSource('p', AT), team: () => team, review: () => true, enable });
    act(() => q<HTMLButtonElement>('[data-flow-edit-text]')!.click());
    const steps = (last: string, returned = '') => `format = 1\nname = "x"\nslots = ["developer"]\n
[[steps]]\nid = "take"\nkind = "take"\nnext = "give"\n
[[steps]]\nid = "give"\nkind = "give"\nslot = "developer"\nnext = "wait"\n
[[steps]]\nid = "wait"\nkind = "wait"\nfor = "reported"\nnext = "ask"\n
[[steps]]\nid = "ask"\nkind = "ask"\nfor = "review"\nnext = "${last}"\n${returned}
[[steps]]\nid = "after"\nkind = "give"\nslot = "developer"\nnext = "end"\n
[[steps]]\nid = "end"\nkind = "wait"\nfor = "reported"\nnext = "take"\n`;
    const box = () => q<HTMLTextAreaElement>('[data-flow-text]')!;
    setText(box(), steps('after'));
    expect(q('[data-flow-setup-reason]')?.textContent).toBe('Step 5 gives the task to an agent after you accept it. Accepted work is done, so remove that step');
    setText(box(), steps('take', 'returned = "after"\n'));
    expect(q('[data-flow-setup-reason]')?.textContent ?? '').not.toContain('after you accept it');
  });

  it('keeps Start off and names the step when a flow moves the task right after it gives it (t-17325)', () => {
    const team = { ...DEMO_TEAM, roles: DEMO_TEAM.roles.map((r) => (r.agent ? { ...r, agent: { ...r.agent, running: true } } : r)) };
    mount({ ...fixedFlowSource('p', AT), team: () => team, review: () => true, enable: vi.fn(async () => undefined) });
    act(() => q<HTMLButtonElement>('[data-flow-edit-text]')!.click());
    const steps = (next: string) => `format = 1\nname = "x"\nslots = ["developer"]\n
[[steps]]\nid = "take"\nkind = "take"\nnext = "give"\n
[[steps]]\nid = "give"\nkind = "give"\nslot = "developer"\nnext = "${next}"\n
[[steps]]\nid = "aside"\nkind = "move"\ncolumn = "blocked"\nnext = "end"\n
[[steps]]\nid = "end"\nkind = "wait"\nfor = "reported"\nnext = "take"\n`;
    setText(q<HTMLTextAreaElement>('[data-flow-text]')!, steps('aside'));
    expect(q('[data-flow-setup-reason]')?.textContent)
      .toBe('Step 3 moves the task away right after it is given to an agent. Add a step before it that waits for the agent, or remove it');
    expect(q<HTMLButtonElement>('[data-flow-start]')!.disabled).toBe(true);
    // The person's drawing is told too, not only its text.
    act(() => q<HTMLButtonElement>('[data-flow-edit-text]')!.click());
    expect(q('[data-flow-text]')).toBeNull();
    expect(q('[data-flow-setup-reason]')?.textContent).toContain('Step 3 moves the task away');
  });

  it('keeps Start off, saying why, while a flow that waits for a Review decision is set up on a board without Review (t-6476)', () => {
    const team = { ...DEMO_TEAM, roles: DEMO_TEAM.roles.map((r) => (r.agent ? { ...r, agent: { ...r.agent, running: true } } : r)) };
    mount({ ...fixedFlowSource('p', AT), team: () => team, review: () => false });
    expect(q('[data-flow-setup-reason]')?.textContent).toBe('Review is off for this project, and this flow waits for your Review decision');
    // A setting, not something waiting on the person: neutral, never amber.
    expect(q('[data-flow-setup-reason]')!.className).toContain('text-muted');
    expect(q('[data-flow-setup-reason]')!.className).not.toContain('text-needs-you');
    expect(q<HTMLButtonElement>('[data-flow-start]')!.disabled).toBe(true);
    expect(q('[data-flow-review-on]')).toBeNull();
    // With Review on, nothing holds it back.
    host.remove(); document.body.innerHTML = '';
    mount({ ...fixedFlowSource('p', AT), team: () => team, review: () => true });
    expect(q('[data-flow-setup-reason]')).toBeNull();
    expect(q<HTMLButtonElement>('[data-flow-start]')!.disabled).toBe(false);
  });

  it('says the same for a flow whose wait, not a question, needs the Review decision (t-15675)', () => {
    const team = { ...DEMO_TEAM, roles: DEMO_TEAM.roles.map((r) => (r.agent ? { ...r, agent: { ...r.agent, running: true } } : r)) };
    mount({ ...fixedFlowSource('p', AT), team: () => team, review: () => false });
    act(() => q<HTMLButtonElement>('[data-flow-edit-text]')!.click());
    const text = q<HTMLTextAreaElement>('[data-flow-text]')!;
    const waits = text.value.replace(/kind = "ask"\nfor = "review"\nreturned = [^\n]*/, 'kind = "wait"\nfor = "review_decided"');
    expect(waits).not.toBe(text.value);
    setText(text, waits);
    expect(q('[data-flow-setup-reason]')?.textContent).toContain('Review is off for this project');
    expect(q<HTMLButtonElement>('[data-flow-start]')!.disabled).toBe(true);
  });

  it('offers to turn a shared board’s Review on from the reason, after the confirm (t-6479)', async () => {
    const team = { ...DEMO_TEAM, roles: DEMO_TEAM.roles.map((r) => (r.agent ? { ...r, agent: { ...r.agent, running: true } } : r)) };
    const turn = vi.fn(async () => {});
    mount({ ...fixedFlowSource('p', AT), team: () => team, review: () => false, reviewSwitch: () => turn });
    act(() => q<HTMLButtonElement>('[data-flow-review-on]')!.click());
    expect(document.querySelector('[data-review-confirm]')?.getAttribute('data-review-confirm')).toBe('on');
    expect(turn).not.toHaveBeenCalled();
    await act(async () => q<HTMLButtonElement>('[data-review-confirm-go]')!.click());
    expect(turn).toHaveBeenCalledWith(true);
  });

  it('says a refused text in words, with the reading’s code, and keeps Start off', () => {
    mount(fixedFlowSource('p', AT));
    act(() => q<HTMLButtonElement>('[data-flow-edit-text]')!.click());
    setText(q<HTMLTextAreaElement>('[data-flow-text]')!, LEAD_DEV_REVIEW_TOML.replace('next = "tests-passed"', 'next = "give-reviewer"'));
    expect(q('[data-flow-refused]')?.getAttribute('data-flow-refused')).toBe('branch');
    expect(q('[data-flow-refused]')?.textContent).toMatch(/^Step tests: /);
    expect(q('[data-flow-setup-reason]')?.textContent).toBe('The text is not a flow yet');
    expect(q<HTMLButtonElement>('[data-flow-start]')!.disabled).toBe(true);
  });

  it('finds a running member of a role even when a stopped member precedes it (F2725)', () => {
    const team = {
      ...DEMO_TEAM,
      roles: [
        { role: 'developer' as const, agent: { name: 'old-dev', machine: 'Server', running: false } },
        { role: 'developer' as const, agent: { name: 'live-dev', machine: 'Laptop', running: true } },
        { role: 'reviewer' as const, agent: { name: 'rev', machine: 'Laptop', running: true } },
      ],
    };
    mount({ ...fixedFlowSource('p', AT), team: () => team });
    expect(q('[data-flow-part="developer"]')?.textContent).toContain('live-dev');
    expect(q('[data-flow-part="developer"]')?.textContent).not.toContain('not running');
    expect(q('[data-flow-setup-reason]')).toBeNull();
    expect(q<HTMLButtonElement>('[data-flow-start]')!.disabled).toBe(false);
  });

  it('opens the selected machine’s permission and preserves the flow draft', () => {
    mount(fixedFlowSource('p', AT));
    act(() => q<HTMLButtonElement>('[data-flow-edit-step="0"]')!.click());
    const label = q<HTMLInputElement>('[data-flow-edit-field="label"]')!;
    const setValue = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!;
    act(() => { setValue.call(label, 'docs'); label.dispatchEvent(new Event('input', { bubbles: true })); });
    act(() => label.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true })));
    const tasks = q<HTMLSelectElement>('[data-flow-limit="tasks"]')!;
    act(() => { tasks.value = '5'; tasks.dispatchEvent(new Event('change', { bubbles: true })); });
    act(() => q<HTMLInputElement>('[data-flow-skip]')!.click());
    const windows = q<HTMLButtonElement>('[aria-label="Manage Windows PC"]')!;
    const laptop = q<HTMLButtonElement>('[aria-label="Manage Laptop"]')!;
    act(() => windows.click());
    expect(windows.getAttribute('aria-expanded')).toBe('true');
    const panel = () => q('[aria-label="Flow permission"]');
    expect(panel()?.textContent).toContain('agora node flow give_and_check');
    expect(panel()?.textContent).toContain('%USERPROFILE%\\.agora\\data\\policy');

    act(() => laptop.click());
    expect(windows.getAttribute('aria-expanded')).toBe('false');
    expect(panel()?.textContent).toContain('~/.agora/data/policy');
    act(() => laptop.click());
    expect(panel()).toBeNull();
    expect(label.value).toBe('docs');
    expect(tasks.value).toBe('5');
    expect(q<HTMLInputElement>('[data-flow-skip]')!.checked).toBe(true);
    expect(q('[data-flow-setup]')).not.toBeNull();
  });

  it('keeps the text editor and Who does each part visible, and disables Show the steps while text is invalid (t-6971)', () => {
    mount(fixedFlowSource('p', AT));
    act(() => q<HTMLButtonElement>('[data-flow-edit-text]')!.click());
    setText(q<HTMLTextAreaElement>('[data-flow-text]')!, LEAD_DEV_REVIEW_TOML.replace('argv = ["cargo", "test"]', 'argv = []'));
    const toggle = q<HTMLButtonElement>('[data-flow-edit-text]')!;
    expect(toggle.disabled).toBe(true);
    act(() => toggle.click());
    expect(q<HTMLTextAreaElement>('[data-flow-text]')).not.toBeNull();
    expect(document.querySelectorAll('[data-flow-part]')).toHaveLength(2);
    expect(q<HTMLSelectElement>('[data-flow-part="developer"] select')!.disabled).toBe(true);
  });

  it('offers the templates as cards, starts from the one chosen and asks before it replaces edits (t-11010)', () => {
    mount(fixedFlowSource('p', AT));
    const cards = [...document.querySelectorAll<HTMLButtonElement>('[data-flow-template]')];
    expect(cards.map((c) => c.dataset.flowTemplate)).toEqual(FLOW_TEMPLATES.map((x) => x.name));
    expect(cards.filter((c) => c.getAttribute('aria-checked') === 'true').map((c) => c.dataset.flowTemplate)).toEqual(['lead-dev-review']);
    expect(cards[0]!.querySelectorAll('.flow-template__step').length).toBeGreaterThan(9 - 1);
    act(() => q<HTMLButtonElement>('[data-flow-template="dev-review"]')!.click());
    expect(q('[data-flow-setup-name]')?.textContent).toBe('dev-review');
    expect(document.querySelectorAll('[data-flow-step]')).toHaveLength(7);
    expect(q('[data-flow-template="dev-review"]')!.getAttribute('aria-checked')).toBe('true');
    // The person's own edits are not replaced by a click on another card without a confirmation.
    act(() => q<HTMLButtonElement>('[data-flow-edit-text]')!.click());
    const edited = FLOW_TEMPLATES[1]!.text.replace('A task passed its review.', 'Reviewed.');
    setText(q<HTMLTextAreaElement>('[data-flow-text]')!, edited);
    act(() => q<HTMLButtonElement>('[data-flow-template="unblock"]')!.click());
    expect(q('[data-flow-reset-confirm]')).not.toBeNull();
    expect(q<HTMLTextAreaElement>('[data-flow-text]')!.value).toBe(edited);
    act(() => q<HTMLButtonElement>('[data-flow-reset-go]')!.click());
    expect(q('[data-flow-reset-confirm]')).toBeNull();
    expect(q('[data-flow-setup-name]')?.textContent).toBe('unblock');
    expect(q('[data-flow-template="unblock"]')!.getAttribute('aria-checked')).toBe('true');
    // Paste hides the cards.
    const paste = [...document.querySelectorAll<HTMLButtonElement>('[data-flow-setup] .kit-seg [role="radio"]')][1]!;
    act(() => paste.click());
    expect(q('[data-flow-templates]')).toBeNull();
  });

  it('asks before overwriting edited flow text when switching back to the template (t-6971)', () => {
    mount(fixedFlowSource('p', AT));
    act(() => q<HTMLButtonElement>('[data-flow-edit-text]')!.click());
    const edited = LEAD_DEV_REVIEW_TOML.replace('cargo', 'pytest');
    setText(q<HTMLTextAreaElement>('[data-flow-text]')!, edited);
    const radios = [...document.querySelectorAll<HTMLButtonElement>('[data-flow-setup] [role="radio"]')];
    const templateBtn = radios[0]!;
    const pasteBtn = radios[1]!;
    act(() => pasteBtn.click());
    expect(q<HTMLTextAreaElement>('[data-flow-text]')!.value).toBe(edited);
    act(() => templateBtn.click());
    expect(q('[data-flow-reset-confirm]')).not.toBeNull();
    expect(q<HTMLTextAreaElement>('[data-flow-text]')!.value).toBe(edited);
    act(() => q<HTMLButtonElement>('[data-flow-reset-keep]')!.click());
    expect(q('[data-flow-reset-confirm]')).toBeNull();
    expect(q<HTMLTextAreaElement>('[data-flow-text]')!.value).toBe(edited);
    act(() => templateBtn.click());
    act(() => q<HTMLButtonElement>('[data-flow-reset-go]')!.click());
    expect(q('[data-flow-reset-confirm]')).toBeNull();
    expect(document.querySelectorAll('[data-flow-step]')).toHaveLength(9);
  });

  it('shows both blocking reasons together, keeps footer actions grouped, and drops file wording (t-6972)', () => {
    mount({ ...fixedFlowSource('p', AT), review: () => false });
    const reason = q('[data-flow-setup-reason]')?.textContent ?? '';
    expect(reason).toContain('Review is off for this project');
    expect(reason).toContain('Reviewer has no running agent');
    expect(reason).toContain(' · ');
    expect(q('.flow-setup__actions [data-flow-start]')).not.toBeNull();
    expect(document.querySelectorAll('.flow-limit')).toHaveLength(4);
    expect(q('[data-flow-setup]')!.textContent).not.toContain('flow’s file');
  });

  it('localizes standard role slot labels in Turkish setup dialog (t-6972)', () => {
    setLanguage('tr');
    mount(fixedFlowSource('p', AT));
    expect(q('[data-flow-part="developer"]')!.textContent).toContain('Geliştirici');
    expect(q('[data-flow-part="reviewer"]')!.textContent).toContain('İnceleyen');
    expect(q('[data-flow-part="developer"]')!.textContent).not.toContain('Developer');
    expect(q('[data-flow-part="reviewer"]')!.textContent).not.toContain('Reviewer');
  });

  it('offers 1 and 3 in Limits → Tasks and passes the chosen trial cap through confirmation (t-6976)', async () => {
    const enable = vi.fn(async (_p: string, _r: FlowEnableRequest) => {});
    const team = { ...DEMO_TEAM, roles: DEMO_TEAM.roles.map((r) => (r.agent ? { ...r, agent: { ...r.agent, running: true } } : r)) };
    mount({ ...fixedFlowSource('p', AT), team: () => team, enable });
    const tasksSelect = q<HTMLSelectElement>('[data-flow-limit="tasks"]')!;
    expect([...tasksSelect.options].map((o) => o.value)).toEqual(['1', '3', '5', '10', '20', '50', '100']);
    act(() => { tasksSelect.value = '1'; tasksSelect.dispatchEvent(new Event('change', { bubbles: true })); });
    await openConfirm();
    expect(q('[data-flow-sign-confirm]')!.textContent).toContain('1 task');
    await act(async () => q<HTMLButtonElement>('[data-flow-sign-go]')!.click());
    expect(enable.mock.calls[0]![1].limits.tasks).toBe(1);
  });

  it('says which machine does not trust this device, and asks before it leaves changes for this device’s page (t-17060)', () => {
    const base = fixedFlowSource('p', AT);
    const source = { ...base, machines: (key: string) => base.machines(key).map((m, i) => (i === 0 ? { ...m, untrusted: true as const } : m)) };
    location.hash = '#/projects/p/flow';
    mount(source);
    const said = document.querySelectorAll('[data-flow-machine-untrusted]');
    expect(said).toHaveLength(1);
    expect(said[0]!.textContent).toContain('Doesn’t trust this device yet');
    act(() => q<HTMLInputElement>('[data-flow-skip]')!.click());
    act(() => said[0]!.querySelector('button')!.click());
    expect(location.hash).toBe('#/projects/p/flow');
    act(() => [...document.querySelectorAll<HTMLButtonElement>('button')].find((b) => b.textContent === t('draft-discard'))!.click());
    expect(location.hash).toBe('#/device');
    location.hash = '';
  });

  it('warns before signing based on the bound agents’ machines, not just any machine (t-6976, t-6979)', async () => {
    const teamOnLaptop = {
      ...DEMO_TEAM,
      roles: [
        { role: 'developer' as const, agent: { node: 'laptop', name: 'dev-lap', machine: 'Laptop', running: true } },
        { role: 'reviewer' as const, agent: { node: 'winpc', name: 'rev-win', machine: 'Windows PC', running: true } },
      ],
    };
    // Developer runs on Laptop (give_and_check) and Reviewer on Windows PC (give): no warning.
    mount({ ...fixedFlowSource('p', AT), team: () => teamOnLaptop });
    expect(q('[data-flow-machine-warn]')).toBeNull();
    host.remove(); document.body.innerHTML = '';

    // DEMO_TEAM has Developer on Windows PC (give) even though Laptop has give_and_check: warns specifically about Developer on Windows PC!
    const demoRunning = { ...DEMO_TEAM, roles: DEMO_TEAM.roles.map((r) => (r.agent ? { ...r, agent: { ...r.agent, running: true } } : r)) };
    mount({ ...fixedFlowSource('p', AT), team: () => demoRunning });
    const devWarn = q('[data-flow-machine-warn="no-checks"]')!;
    expect(devWarn.textContent).toContain('Developer');
    expect(devWarn.textContent).toContain('Windows PC');
    expect(devWarn.textContent).toContain('Receive tasks and run checks');
    expect(devWarn.textContent).not.toContain('flow =');
    const manage = devWarn.querySelector<HTMLButtonElement>('button')!;
    expect(manage.textContent).toBe('Manage Windows PC');
    act(() => manage.click());
    const row = q('[data-flow-machine="give"]')!;
    expect(row.querySelector('[aria-label="Flow permission"]')?.textContent).toContain('agora node flow give_and_check');
    expect(document.activeElement).toBe(row.querySelector('button'));
    host.remove(); document.body.innerHTML = '';

    // Bound Reviewer on an off machine while Laptop has give_and_check: warns about Reviewer on Build server!
    const revOnOff = {
      ...DEMO_TEAM,
      roles: [
        { role: 'developer' as const, agent: { node: 'laptop', name: 'dev-lap', machine: 'Laptop', running: true } },
        { role: 'reviewer' as const, agent: { node: 'build', name: 'rev-off', machine: 'Build server', running: true } },
      ],
    };
    mount({ ...fixedFlowSource('p', AT), team: () => revOnOff });
    const revWarn = q('[data-flow-machine-warn="off"]')!;
    expect(revWarn.textContent).toContain('Reviewer');
    expect(revWarn.textContent).toContain('Build server');
    host.remove(); document.body.innerHTML = '';

    // All machines off: warns in setup and repeats in signing confirmation, naming the off machine.
    mount({ ...fixedFlowSource('p', AT), team: () => demoRunning, machines: () => [{ id: 'm1', name: 'Server', choice: 'off' }] });
    const offWarn = q('[data-flow-machine-warn="off"]')!;
    expect(offWarn.textContent).toContain('Flow permission');
    expect(offWarn.textContent).toContain('“Receive tasks”');
    expect(offWarn.querySelector('button')?.textContent).toBe('Manage Server');
    await openConfirm();
    expect(q('[data-flow-sign-warn="off"]')).not.toBeNull();
    expect(q('[data-flow-sign-machine="off"]')!.textContent).toContain('Server');
    host.remove(); document.body.innerHTML = '';

    // Only `give` (no `give_and_check`) while step 4 is a check: warns about check steps.
    mount({ ...fixedFlowSource('p', AT), team: () => demoRunning, machines: () => [{ id: 'm1', name: 'Server', choice: 'give' }] });
    const checkWarn = q('[data-flow-machine-warn="no-checks"]')!;
    expect(checkWarn.textContent).toContain('“Receive tasks and run checks”');
    expect(checkWarn.textContent).toContain('step 4');
    await openConfirm();
    expect(q('[data-flow-sign-warn="no-checks"]')).not.toBeNull();
  });

  it('shows work and check permission warnings together and carries them into signing', async () => {
    const team = {
      ...DEMO_TEAM,
      roles: [
        { role: 'developer' as const, agent: { node: 'winpc', name: 'Dev', machine: 'Windows PC', running: true } },
        { role: 'reviewer' as const, agent: { node: 'build', name: 'Rev', machine: 'Build server', running: true } },
      ],
    };
    mount({ ...fixedFlowSource('p', AT), team: () => team });
    const warnings = [...document.querySelectorAll('[data-flow-machine-warn]')];
    expect(warnings.map((w) => w.getAttribute('data-flow-machine-warn'))).toEqual(['off', 'no-checks']);
    const messages = warnings.map((w) => w.querySelector('[role="alert"]')?.textContent);
    expect(messages[0]).toContain('Reviewer runs on Build server');
    expect(messages[1]).toContain('so step 4 can run there.');
    expect(warnings.map((w) => w.querySelector('button')?.textContent)).toEqual(['Manage Build server', 'Manage Windows PC']);
    for (const [index, choice] of ['off', 'give'].entries()) {
      act(() => warnings[index]!.querySelector('button')!.click());
      const row = q(`[data-flow-machine="${choice}"]`)!;
      expect(document.activeElement).toBe(row.querySelector('button'));
      expect(row.querySelector('[aria-label="Flow permission"]')).not.toBeNull();
      expect(document.querySelectorAll('[aria-label="Flow permission"]')).toHaveLength(1);
    }
    await openConfirm();
    expect([...document.querySelectorAll('[data-flow-sign-warn]')].map((w) => w.textContent)).toEqual(messages);
  });

  it('shows an offline machine’s status without a project-wide policy warning', async () => {
    const team = { ...DEMO_TEAM, roles: DEMO_TEAM.roles.map((role) => role.agent ? { ...role, agent: { ...role.agent, running: true } } : role) };
    mount({
      ...fixedFlowSource('p', AT),
      team: () => team,
      machines: () => [{ id: 'offline', name: 'Offline PC', choice: 'off', online: false }],
    });
    expect(q('[data-flow-machine="off"]')?.textContent).toContain('Status unavailable');
    expect(q('[data-flow-machine-warn]')).toBeNull();
    await openConfirm();
    expect(q('[data-flow-sign-machine="off"]')?.textContent).toContain('Offline PC (Status unavailable)');
    expect(q('[data-flow-sign-warn]')).toBeNull();
  });

  it('points to a give-only machine even when the same role can run checks elsewhere', async () => {
    const team = {
      ...DEMO_TEAM,
      roles: [
        { role: 'developer' as const, agent: { node: 'laptop', name: 'Dev 1', machine: 'Laptop', running: true } },
        { role: 'developer' as const, agent: { node: 'winpc', name: 'Dev 2', machine: 'Windows PC', running: true } },
        { role: 'developer' as const, agent: { node: 'build', name: 'Dev 3', machine: 'Build server', running: true } },
        { role: 'reviewer' as const, agent: { node: 'laptop', name: 'Rev', machine: 'Laptop', running: true } },
      ],
    };
    mount({ ...fixedFlowSource('p', AT), team: () => team });
    const warnings = [...document.querySelectorAll('[data-flow-machine-warn]')];
    expect(warnings.map((w) => w.getAttribute('data-flow-machine-warn'))).toEqual(['no-checks']);
    const warning = warnings[0]!;
    const message = 'Developer can receive work on Windows PC, where checks are disabled. Under Flow permission, choose “Receive tasks and run checks” so step 4 can run there.';
    expect(warning.querySelector('[role="alert"]')?.textContent).toBe(message);
    expect([...warning.querySelectorAll('button')].map((button) => button.textContent)).toEqual(['Manage Windows PC']);
    await openConfirm();
    expect(q('[data-flow-sign-warn="no-checks"]')?.textContent).toBe(message);
  });

  it.each([
    { restrictedRole: 'developer', stepsText: 'step 3' },
    { restrictedRole: 'reviewer', stepsText: 'steps 3, 6' },
  ] as const)('shows only check steps that the $restrictedRole can run', ({ restrictedRole, stepsText }) => {
    const team = {
      ...DEMO_TEAM,
      roles: (['developer', 'reviewer'] as const).map((role) => ({
        role,
        agent: role === restrictedRole
          ? { node: 'winpc', name: role, machine: 'Windows PC', running: true }
          : { node: 'laptop', name: role, machine: 'Laptop', running: true },
      })),
    };
    const check = (id: string, to: number): FlowStep =>
      ({ id, kind: 'check', argv: ['cargo', 'test'], dir: '.', timeoutS: 600, env: [], next: { to } });
    const steps: FlowStep[] = [
      { id: 'take', kind: 'take', column: 'todo', next: { to: 1 } },
      { id: 'assign-developer', kind: 'give', slot: 'developer', next: { to: 2 } },
      check('developer-check', 3),
      { id: 'developer-result', kind: 'branch', ifTrue: { to: 0 }, ifFalse: { to: 1, max: 1, exhausted: { to: 4 } } },
      { id: 'assign-reviewer', kind: 'give', slot: 'reviewer', next: { to: 5 } },
      check('reviewer-check', 6),
      { id: 'reviewer-result', kind: 'branch', ifTrue: { to: 0 }, ifFalse: { to: 2, max: 1 } },
    ];
    mount({ ...fixedFlowSource('p', AT), team: () => team });
    act(() => q<HTMLButtonElement>('[data-flow-edit-text]')!.click());
    setText(q<HTMLTextAreaElement>('[data-flow-text]')!, writeFlow({
      name: 'reassigned-checks', slots: ['developer', 'reviewer'], steps,
    }));

    const warning = q('[data-flow-machine-warn="no-checks"]')!;
    expect(warning.textContent).toContain(`so ${stepsText} can run there.`);
    const manage = warning.querySelector<HTMLButtonElement>('button')!;
    expect(manage.textContent).toBe('Manage Windows PC');
    act(() => manage.click());
    expect(document.activeElement).toBe(q('[data-flow-machine="give"] button'));
  });

  it('localizes the signing confirmation and machine warnings in Turkish (t-6976)', async () => {
    setLanguage('tr');
    const team = { ...DEMO_TEAM, roles: DEMO_TEAM.roles.map((r) => (r.agent ? { ...r, agent: { ...r.agent, running: true } } : r)) };
    mount({ ...fixedFlowSource('p', AT), team: () => team, machines: () => [{ id: 'm1', name: 'Sunucu', choice: 'off' }] });
    const warning = q('[data-flow-machine-warn="off"] [role="alert"]')!.textContent;
    expect(warning).toContain('Akış izni');
    expect(warning).toContain('“Görev alır”');
    await openConfirm();
    expect(q('[data-flow-sign-warn="off"]')!.textContent).toBe(warning);
    const confirm = q('[data-flow-sign-confirm]')!;
    expect(confirm.textContent).toContain('İmzala ve başlat');
    expect(confirm.textContent).toContain('lead-dev-review');
    expect(q('[data-flow-sign-check-context]')!.textContent).toContain('ek onay istemeden');
    expect(q('[data-flow-sign-machine="off"]')!.textContent).toContain('Sunucu');
  });

  it('strips hidden/bidi characters from check argv, folder, env pairs and metric after in confirmation (t-6976)', async () => {
    const team = { ...DEMO_TEAM, roles: DEMO_TEAM.roles.map((r) => (r.agent ? { ...r, agent: { ...r.agent, running: true } } : r)) };
    mount({ ...fixedFlowSource('p', AT), team: () => team });
    act(() => q<HTMLButtonElement>('[data-flow-edit-text]')!.click());
    const spoofed = LEAD_DEV_REVIEW_TOML.replace(
      'argv = ["cargo", "test"]',
      'argv = ["cargo", "te\\u202Est\\u200B"]\ndir = "src\\u202E/ok"\nenv = { LD_PRELOAD = "/tmp/\\u200Bx.so" }\nmetric = { after = "cov\\u202E:", at_least = 80 }',
    );
    setText(q<HTMLTextAreaElement>('[data-flow-text]')!, spoofed);
    await openConfirm();
    const text = q('[data-flow-sign-check="4"]')!.textContent!;
    expect(text).toContain('cargo te\\u{202e}st\\u{200b}');
    expect(text).toContain('folder src\\u{202e}/ok');
    expect(text).toContain('env: LD_PRELOAD=/tmp/\\u{200b}x.so');
    expect(text).toContain('cov\\u{202e}:');
    expect(text).not.toMatch(/[\u200B\u202E]/);
  });

  it('refuses a stale confirmation left open past 10 minutes and asks to review again (t-6976)', async () => {
    const enable = vi.fn(async () => {});
    const team = { ...DEMO_TEAM, roles: DEMO_TEAM.roles.map((r) => (r.agent ? { ...r, agent: { ...r.agent, running: true } } : r)) };
    let clock = AT;
    const src = fixedFlowSource('p', AT);
    const dynamicSrc: FlowSource = { ...src, get now() { return clock; }, team: () => team, enable };
    mount(dynamicSrc);
    await openConfirm();
    clock = AT + 11 * 60_000;
    await act(async () => q<HTMLButtonElement>('[data-flow-sign-go]')!.click());
    expect(enable).not.toHaveBeenCalled();
    expect(q('[data-flow-sign-confirm]')).toBeNull();
    expect(q('[data-flow-setup]')!.textContent).toContain('timed out');
  });

  it('shows the flow name in the visual view, running agent count per role, and live matching task count (t-6976)', () => {
    const team = {
      ...DEMO_TEAM,
      roles: [
        { role: 'developer' as const, agent: { name: 'dev-1', machine: 'Server', running: true } },
        { role: 'developer' as const, agent: { name: 'dev-2', machine: 'Laptop', running: true } },
        { role: 'developer' as const, agent: { name: 'dev-3', machine: 'Mac', running: true } },
        { role: 'developer' as const, agent: { name: 'dev-old', machine: 'Old', running: false } },
        { role: 'reviewer' as const, agent: { name: 'rev-1', machine: 'Laptop', running: true } },
      ],
    };
    const matchingTasks = vi.fn((_k: string, col: 'todo' | 'blocked', label?: string) => (col === 'todo' && label === 'flow' ? 1 : col === 'todo' && !label ? 4 : 0));
    mount({ ...fixedFlowSource('p', AT), team: () => team, matchingTasks });
    // Flow name shown in the visual view.
    expect(q('[data-flow-setup-name]')?.textContent).toBe('lead-dev-review');
    // Role with 3 running holders shows count (+2 more running).
    const devPart = q('[data-flow-part="developer"] [data-flow-part-running]')!;
    expect(devPart.getAttribute('data-flow-part-running')).toBe('3');
    expect(devPart.textContent).toContain('dev-1 on Server (+2 more running)');
    // Live count of matching open tasks shown on Step 1.
    // The template takes only cards labelled "flow": the live count is the labelled one.
    expect(q('[data-flow-take-matches]')?.textContent).toBe('1 matching open task now');
    // Clearing the label of Step 1 counts every To do card (4) and shows the warning.
    act(() => q<HTMLButtonElement>('[data-flow-edit-step="0"]')!.click());
    const labelInput = q<HTMLInputElement>('[data-flow-edit-field="label"]')!;
    const setVal = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!;
    act(() => { setVal.call(labelInput, ''); labelInput.dispatchEvent(new Event('input', { bubbles: true })); });
    act(() => { labelInput.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true })); });
    expect(q('[data-flow-take-matches]')?.textContent).toBe('4 matching open tasks now');
  });

  it('includes forward edge notes and Take label + live match count in signing confirmation (t-6979)', async () => {
    const team = { ...DEMO_TEAM, roles: DEMO_TEAM.roles.map((r) => (r.agent ? { ...r, agent: { ...r.agent, running: true } } : r)) };
    const matchingTasks = vi.fn((_k: string, col: 'todo' | 'blocked', label?: string) => (col === 'todo' && label === 'flow' ? 1 : 0));
    mount({ ...fixedFlowSource('p', AT), team: () => team, matchingTasks });
    act(() => q<HTMLButtonElement>('[data-flow-edit-text]')!.click());
    const withForwardNote = LEAD_DEV_REVIEW_TOML
      .replace(
        'id = "wait-developer"\nkind = "wait"\nfor = "reported"\nnext = "tests"',
        'id = "wait-developer"\nkind = "wait"\nfor = "reported"\nseconds = 7200\nnext = "tests"\ntimeout = { to = "tell-leader", note = "Developer timed out." }',
      );
    setText(q<HTMLTextAreaElement>('[data-flow-text]')!, withForwardNote);
    await openConfirm();
    const takeText = q('[data-flow-sign-take="1"]')!.textContent!;
    expect(takeText).toContain('To do');
    expect(takeText).toContain('labelled “flow”');
    expect(takeText).toContain('1 matching open task now');
    expect(q('[data-flow-sign-note="3:9"]')!.textContent).toContain('Developer timed out.');
  });

  it('shows a scroll cue inside the sticky footer when setup steps extend below the fold and hides it at the bottom (t-6976, t-6979)', () => {
    mount(fixedFlowSource('p', AT));
    const dialog = q<HTMLDivElement>('[data-flow-setup]')!;
    let scrollTop = 0;
    Object.defineProperty(dialog, 'scrollHeight', { configurable: true, get: () => 900 });
    Object.defineProperty(dialog, 'clientHeight', { configurable: true, get: () => 500 });
    Object.defineProperty(dialog, 'scrollTop', { configurable: true, get: () => scrollTop, set: (v: number) => { scrollTop = v; } });
    act(() => { dialog.dispatchEvent(new Event('scroll')); });
    expect(q('.flow-setup__foot [data-flow-scroll-cue]')?.textContent).toContain('More steps below');
    scrollTop = 400;
    act(() => { dialog.dispatchEvent(new Event('scroll')); });
    expect(q('[data-flow-scroll-cue]')).toBeNull();
  });

  it('takes only labelled cards by default: shows the label as "Which cards", defaults Tasks to 3 (t-6990)', () => {
    mount({ ...fixedFlowSource('p', AT), flow: () => undefined }, undefined);
    expect(LEAD_DEV_REVIEW_TOML).toContain('kind = "take"\ncolumn = "todo"\nlabel = "flow"');
    expect(q('[data-flow-take-any-row]')).toBeNull();
    act(() => q<HTMLButtonElement>('[data-flow-edit-step="0"]')!.click());
    expect(q('[data-flow-edit-field="label"]')!.closest('.flow-edit__field')!.textContent).toContain('Which cards');
    expect(q<HTMLInputElement>('[data-flow-edit-field="label"]')!.value).toBe('flow');
    expect(q('[data-flow-take-hint]')?.textContent).toBe('Only To do cards with this label are taken.');
    expect(q('[data-flow-take-any]')).toBeNull();
    expect(q<HTMLSelectElement>('select[data-flow-limit="tasks"]')?.value).toBe('3');
  });

  it('warns "takes ANY card" in the steps and the confirmation when a take step has no label (t-6990)', async () => {
    const team = { ...DEMO_TEAM, roles: DEMO_TEAM.roles.map((r) => (r.agent ? { ...r, agent: { ...r.agent, running: true } } : r)) };
    mount({ ...fixedFlowSource('p', AT), team: () => team });
    act(() => q<HTMLButtonElement>('[data-flow-edit-text]')!.click());
    setText(q<HTMLTextAreaElement>('[data-flow-text]')!, LEAD_DEV_REVIEW_TOML.replace('label = "flow"\n', ''));
    act(() => q<HTMLButtonElement>('[data-flow-edit-text]')!.click());
    expect(q('[data-flow-take-any-row]')?.textContent).toBe('Takes ANY card in To do, with any label. Add a label to take only some.');
    act(() => q<HTMLButtonElement>('[data-flow-edit-step="0"]')!.click());
    expect(q('[data-flow-take-any]')).not.toBeNull();
    await openConfirm();
    expect(q('[data-flow-sign-take-any]')?.textContent).toContain('Takes ANY card in To do');
  });

  it('warns that a give will be refused when a bound agent acts without asking and the box is not ticked (t-6990)', () => {
    const team = {
      ...DEMO_TEAM,
      roles: DEMO_TEAM.roles.map((r) => (r.agent ? { ...r, agent: { ...r.agent, running: true, ...(r.role === 'developer' ? { actsFreely: true } : {}) } } : r)),
    };
    mount({ ...fixedFlowSource('p', AT), team: () => team });
    expect(q('[data-flow-part-refused="developer"]')?.textContent).toContain('giving tasks to it will be refused');
    expect(q('[data-flow-part-refused="reviewer"]')).toBeNull();
    act(() => q<HTMLInputElement>('[data-flow-skip]')!.click());
    expect(q('[data-flow-part-refused]')).toBeNull();
    act(() => q<HTMLInputElement>('[data-flow-skip]')!.click());
    expect(q('[data-flow-part-refused="developer"]')).not.toBeNull();
  });

  it('ignores stale enable resolution after unmount or flowKey change', async () => {
    const team = { ...DEMO_TEAM, roles: DEMO_TEAM.roles.map((r) => (r.agent ? { ...r, agent: { ...r.agent, running: true } } : r)) };
    let resolveEnable!: () => void;
    const onClose = vi.fn();
    host = document.createElement('div');
    document.body.append(host);
    const root = createRoot(host);
    const src: FlowSource = {
      ...fixedFlowSource('p', AT),
      team: () => team,
      enable: () => new Promise<void>((r) => { resolveEnable = r; }),
    };
    act(() => root.render(<SetupFlowDialog source={src} flowKey="p" onClose={onClose} />));
    await openConfirm();
    await act(async () => { q<HTMLButtonElement>('[data-flow-sign-go]')!.click(); });

    act(() => root.unmount());
    await act(async () => { resolveEnable(); });
    expect(onClose).not.toHaveBeenCalled();
  });

  it('clears turningReview and ignores stale rejection when flowKey changes (F517002)', async () => {
    let rejectOld!: (e: unknown) => void;
    const oldTurnOn = vi.fn(() => new Promise<void>((_, rej) => { rejectOld = rej; }));
    const newTurnOn = vi.fn(async () => {});
    host = document.createElement('div');
    document.body.append(host);
    const root = createRoot(host);
    const makeSrc = (turnOn: (on: boolean) => Promise<void>): FlowSource => ({
      ...fixedFlowSource('p', AT),
      review: () => false,
      reviewSwitch: () => turnOn,
    });

    act(() => root.render(<SetupFlowDialog source={makeSrc(oldTurnOn)} flowKey="p1" onClose={() => {}} />));
    await act(async () => { q<HTMLButtonElement>('[data-flow-review-on]')!.click(); });
    await act(async () => { q<HTMLButtonElement>('[data-review-confirm-go]')!.click(); });
    expect(oldTurnOn).toHaveBeenCalledTimes(1);
    expect(q<HTMLButtonElement>('[data-flow-review-on]')!.disabled).toBe(true);
    const cancel = [...q('[data-flow-setup]')!.querySelectorAll<HTMLButtonElement>('.flow-setup__actions button')]
      .find(button => button.textContent === 'Cancel');
    expect(cancel).toBeDefined();
    await vi.waitFor(() => expect(document.activeElement).toBe(cancel));

    act(() => root.render(<SetupFlowDialog source={makeSrc(newTurnOn)} flowKey="p2" onClose={() => {}} />));
    expect(q<HTMLButtonElement>('[data-flow-review-on]')!.disabled).toBe(false);

    await act(async () => { rejectOld(new Error('stale error')); });
    const alerts = Array.from(document.querySelectorAll('[role="alert"]')).filter((el) => el.textContent?.includes('Could not'));
    expect(alerts).toHaveLength(0);
    act(() => root.unmount());
  });
});
