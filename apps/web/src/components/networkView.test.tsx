// @vitest-environment jsdom
import { readFileSync } from 'node:fs';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { renderToStaticMarkup } from 'react-dom/server';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { GALLERY_NOW, galleryMachineAgents, galleryMachines, galleryPairing } from '../fixtures';
import { setLanguage } from '../i18n';
import type { UpdateActions } from '../net/nodeUpdate';
import { keepRelease, setHubRelease } from '../net/hubRelease';
import type { MachineModel } from '../net/view';
import { NetworkView } from './NetworkView';
import type { PairingUi } from './Pairing';
import { readStyles } from '../design/readStyles';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const NOW = GALLERY_NOW;
const machine = (id: string, os: string): MachineModel => ({ id, name: id, os, online: true, agentsRunning: 0, lastSeenMs: NOW });
const systems = (machines: MachineModel[]) => {
  const html = renderToStaticMarkup(<NetworkView now={NOW} machines={machines} agents={[]} hubName="hub" />);
  return [...html.matchAll(/<bdi data-fact="os">([^<]*)<\/bdi>/g)].map((m) => m[1]);
};
const page = (over: Partial<Parameters<typeof NetworkView>[0]> = {}) =>
  renderToStaticMarkup(<NetworkView now={NOW} machines={galleryMachines} agents={galleryMachineAgents} hubName="localhost:7444" onForget={async () => new Map()} {...over} />);
// The text a person reads (tags and the isolating marks around names stripped).
const text = (html: string) => html.replace(/<[^>]+>/g, ' ').replace(/[⁨⁩]/g, '').replace(/\s+/g, ' ');
// One machine's card, as markup.
const card = (html: string, id: string) => {
  const start = html.indexOf(`<article id="machine-${id}"`);
  return html.slice(start, html.indexOf('</article>', start));
};

describe('My machines: the system (#944, RM-03)', () => {
  afterEach(() => setLanguage('en'));

  it('names each system through the os-* messages, not as the node reports it', () => {
    setLanguage('en');
    expect(systems([machine('a', 'windows'), machine('b', 'macos'), machine('c', 'linux')])).toEqual(['Windows', 'macOS', 'Linux']);
    setLanguage('tr');
    expect(systems([machine('a', 'windows'), machine('b', 'macos'), machine('c', 'linux')])).toEqual(['Windows', 'macOS', 'Linux']);
  });

  it('shows a system it has no words for as reported, and an unknown one as a question mark', () => {
    setLanguage('en');
    expect(systems([machine('a', 'freebsd'), machine('b', '')])).toEqual(['freebsd', '?']);
    // What a node sends is made safe to show: no control or reordering characters.
    expect(systems([machine('a', 'free‮bsd\u0007')])).toEqual(['free bsd']);
  });
});

describe('My machines as cards (redesign PR 9)', () => {
  beforeEach(() => setLanguage('en'));

  it('has no animated or decorative links: no diagram, no dashes, nothing that loops', () => {
    // The state marks and the rings round the agents' logos are the one motion allowed; everything else is still.
    const html = page({ pairing: galleryPairing }).replace(/<svg class="(state__mark|state-ring__line)".*?<\/svg>/g, '');
    expect(html).not.toContain('net-link');
    expect(html).not.toContain('stroke-dasharray');
    expect(html).not.toMatch(/<animate|<path d="M0 /);
    // And the stylesheet no longer has the loop that moved them.
    const css = readStyles();
    expect(css).not.toContain('net-link');
    expect(css).not.toMatch(/@keyframes flow\b/);
  });

  it('says "Your Agora", never "hub", and counts machines online, agents running, what needs you and memory', () => {
    const t = text(page());
    expect(t).toContain('Your Agora');
    expect(t).not.toMatch(/\bhub\b/i);
    // Each count is said name first (a description list), and shown number first.
    expect(t).toContain('machines online 2 of 4');
    expect(t).toContain('agents running 5');
    expect(t).toContain('need you 2');
    expect(t).toContain('memory used by Agora 23 MB');
  });

  it('gives an online machine its system, version and when it was heard, a pill, its agents as rows, a meter and its actions', () => {
    const c = card(page({ onStart: () => {}, onNewTerminal: () => {} }), 'blackview');
    const t = text(c);
    expect(t).toMatch(/blackview Linux · 0\.3\.35 · heard 4 seconds ago Online/);
    expect(c).toContain('kit-pill kit-tone-finished');
    for (const a of ['claude · plum', 'codex · teal', 'opencode · sky', 'claude · amber']) expect(c).toContain(`>${a}<`);
    expect(c.match(/class="kit-row"/g)).toHaveLength(4);
    expect(t).toContain('Agora on this machine 17 MB · 6 terminals open');
    expect(c).toContain('aria-label="75% of the memory Agora uses on all your machines"');
    expect(t).toContain('Start an agent here');
    expect(t).toContain('New terminal');
    expect(c).toContain('aria-label="Manage blackview"');
    // Forget is for an offline machine only (ADR-0073).
    expect(t).not.toContain('Forget');
    // A failed agent is red with its word (ADR-0102).
    expect(card(page(), 'mac')).toContain('kit-tone-danger');
  });

  it('offers to start an agent or a terminal only with a live link', () => {
    const t = text(card(page(), 'blackview'));
    expect(t).not.toContain('Start an agent here');
    expect(t).not.toContain('New terminal');
  });

  it('shows the id once, and only when the name does not already say it', () => {
    const same = text(card(page(), 'blackview'));
    expect(same.split('blackview').length - 1).toBe(1);
    const other = text(card(renderToStaticMarkup(<NetworkView now={NOW} machines={[{ ...machine('node-7f3a', 'linux'), name: 'laptop' }]} agents={[]} hubName="h" />), 'node-7f3a'));
    expect(other.split('node-7f3a').length - 1).toBe(1);
    expect(other).toContain('laptop');
  });

  it('draws an offline machine dashed, says what was running there, and offers a red Forget…', () => {
    const c = card(page(), 'win');
    expect(c).toContain('machine-card--away');
    const t = text(c);
    expect(t).toContain('Windows · 0.3.34 · last seen 2 hours ago Offline');
    expect(t).toContain('2 agents were running');
    expect(t).toContain('They keep going on win. What they did appears here when it connects again.');
    expect(c).toContain('kit-callout kit-tone-accent');
    expect(t).toContain('Manage');
    const details = card(page({ focus: 'win' }), 'win');
    expect(text(details)).toContain('Not coming back?');
    expect(details).toMatch(/data-variant="danger-ghost"[^>]*>.*Forget…/);
    // Without the forget command (the demo), no Forget at all; with no agents running there, no callout.
    expect(text(card(page({ focus: 'win', onForget: undefined }), 'win'))).not.toContain('Forget');
    expect(card(page({ machines: [{ ...galleryMachines[2]!, agentsRunning: 0 }] }), 'win')).not.toContain('kit-callout');
  });

  it('counts every agent not closed, on any machine (one rule everywhere, t-11050), and says "machine" for one', () => {
    const away = { id: 'g9', name: 'codex · rose', kind: 'codex', accent: 'var(--agent-rose)', machine: 'win', machineId: 'win', workspace: 'w', state: 'working' as const, preview: '' };
    expect(text(page({ agents: [...galleryMachineAgents, away] }))).toContain('agents running 6');
    const one = text(renderToStaticMarkup(<NetworkView now={NOW} machines={[machine('solo', 'linux')]} agents={[]} hubName="h" />));
    expect(one).toContain('machine online 1 of 1');
  });

  it('tells two old machines with one host name apart by their ids, on the rows and in the clean-up dialog', () => {
    const old = (id: string): MachineModel => ({ id, name: 'laptop', os: 'linux', online: false, agentsRunning: 0, lastSeenMs: NOW - 3 * 86_400_000 });
    const t = text(renderToStaticMarkup(<NetworkView now={NOW} machines={[old('laptop-a1'), old('laptop-b2')]} agents={[]} hubName="h" />));
    expect(t).toContain('laptop laptop-a1');
    expect(t).toContain('laptop laptop-b2');
  });

  it('keeps old machines apart and folded, with Clean up… (ADR-0073)', () => {
    const html = page();
    expect(html).toMatch(/<details class="kit-card machines-old"><summary[^>]*>One old machine<\/summary>/);
    expect(html).not.toContain('<article id="machine-linux-test"');
    expect(text(html)).toContain('Clean up…');
  });

  it('offers one Add a machine entry point in the owner’s page header', () => {
    const html = page({ owner: true });
    expect(html.match(/aria-controls="machines-add"/g)).toHaveLength(1);
    expect(page({ owner: false })).not.toContain('aria-controls="machines-add"');
  });

  it('shows a request to join in full, in the needs-you tint, with the number before Deny and "Numbers match…"', () => {
    const html = page({ pairing: galleryPairing });
    const start = html.indexOf('pair-card');
    expect(start).toBeGreaterThan(-1);
    expect(html).toContain('pair-card--wide w-full pair-card kit-tone-needs');
    // Who asks: the name, the system and the address each on a row of their own.
    const t = text(html);
    expect(t).toContain('A new machine wants to join Name desk System Linux Address 192.168.1.52');
    const number = html.indexOf('class="pair-number"');
    expect(number).toBeGreaterThan(start);
    expect(number).toBeLessThan(html.indexOf('>Deny<'));
    expect(number).toBeLessThan(html.indexOf('>Numbers match…<'));
    expect(html).toContain('<span>640</span><span>218</span>');
    // It is in place, not floating over the page.
    expect(html).not.toContain('pair-card--float');
  });
});

describe('My machines in a browser', () => {
  let host: HTMLElement;
  let root: Root;
  beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
  afterEach(() => { act(() => root.unmount()); host.remove(); document.body.innerHTML = ''; });
  const button = (label: string | RegExp, within: ParentNode = document) => {
    const b = [...within.querySelectorAll('button')].find((x) => (typeof label === 'string' ? x.textContent === label : label.test(x.textContent ?? '')));
    if (!b) throw new Error(`no button ${label}`);
    return b as HTMLButtonElement;
  };
  const strip = (s: string | null | undefined) => (s ?? '').replace(/[⁨⁩]/g, '');

  it('"Add a machine" shows the steps with agora join and the switch, and never opens the switch by itself', () => {
    const onOpen = vi.fn(async () => true);
    const pairing: PairingUi = { ...galleryPairing, cards: [], onOpen };
    act(() => root.render(<NetworkView now={NOW} machines={galleryMachines} agents={[]} hubName="h" pairing={pairing} />));
    const add = host.querySelector('button[aria-controls="machines-add"][aria-expanded]') as HTMLButtonElement;
    expect(add.getAttribute('aria-expanded')).toBe('false');
    expect(add.dataset.variant).toBe('primary');
    act(() => add.click());
    expect(add.getAttribute('aria-expanded')).toBe('true');
    const steps = host.querySelector('#machines-add') as HTMLElement;
    expect(steps.textContent).toContain('agora join');
    expect(steps.querySelector('code')?.textContent).toBe('agora join');
    expect(button('Allow a new machine to join', steps)).toBeTruthy();
    expect(onOpen).not.toHaveBeenCalled();
    act(() => button('Allow a new machine to join', steps).click());
    expect(onOpen).toHaveBeenCalledTimes(1);
  });

  it('Forget… opens a danger dialog: Keep first and focused, the machine as a row, the refuse box, then "Forget win" in red', async () => {
    const onForget = vi.fn(async (ids: string[]) => new Map(ids.map((id) => [id, undefined])));
    act(() => root.render(<NetworkView now={NOW} machines={galleryMachines} agents={galleryMachineAgents} hubName="h" focus="win" onForget={onForget} />));
    act(() => button('Forget…', host.querySelector('#machine-win') as HTMLElement).click());
    const dialog = document.querySelector('[role="alertdialog"]') as HTMLElement;
    expect(dialog).toBeTruthy();
    expect(strip(dialog.textContent)).toContain('Forget win?');
    expect(dialog.querySelector('.kit-chip.kit-tone-danger')).toBeTruthy();
    // The machine as a row: its system, when it was last seen, what was running there then.
    expect(strip(dialog.querySelector('.forget-row')?.textContent)).toContain('winWindows · 0.3.34 · last seen 2 hours ago · 2 agents were running then; they may still run there');
    const actions = [...dialog.querySelectorAll('button')].filter((b) => b.dataset.variant);
    expect(actions.map((b) => strip(b.textContent))).toEqual(['Keep', 'Forget win']);
    expect(actions.map((b) => b.dataset.variant)).toEqual(['secondary', 'danger']);
    expect(document.activeElement).toBe(actions[0]);
    // The refuse option is a bordered row with its box, its line and its hint.
    const refuse = dialog.querySelector('label.forget-row--check') as HTMLLabelElement;
    expect(refuse.textContent).toBe('Also refuse it if it connects againIt would need a new join code.');
    act(() => (refuse.querySelector('input') as HTMLInputElement).click());
    await act(async () => { actions[1]!.click(); });
    expect(onForget).toHaveBeenCalledWith(['win'], true);
    expect(document.querySelector('[role="alertdialog"]')).toBeNull();
  });

  it('Keep forgets nothing', () => {
    const onForget = vi.fn(async () => new Map());
    act(() => root.render(<NetworkView now={NOW} machines={galleryMachines} agents={[]} hubName="h" focus="win" onForget={onForget} />));
    act(() => button('Forget…', host.querySelector('#machine-win') as HTMLElement).click());
    act(() => button('Keep').click());
    expect(onForget).not.toHaveBeenCalled();
    expect(document.querySelector('[role="alertdialog"]')).toBeNull();
  });

  it('Clean up… lists every old machine ticked, refuses with the plural wording, and shows a refusal in red', async () => {
    const onForget = vi.fn(async (ids: string[]) => new Map(ids.map((id) => [id, 'node.online'])));
    act(() => root.render(<NetworkView now={NOW} machines={galleryMachines} agents={[]} hubName="h" onForget={onForget} />));
    act(() => button('Clean up…').click());
    const dialog = document.querySelector('[role="alertdialog"]') as HTMLElement;
    expect(dialog.textContent).toContain('Clean up one old machine?');
    // The row names the machine and, as on its card, its id once when the name does not say it.
    expect(dialog.querySelector('.forget-row')?.textContent).toContain('linuxlinux-test');
    const boxes = [...dialog.querySelectorAll('ul input[type="checkbox"]')] as HTMLInputElement[];
    expect(boxes.map((b) => b.checked)).toEqual([true]);
    expect(dialog.querySelector('label.forget-row--check')?.textContent).toBe('Also refuse them if they connect againEach would need a new join code.');
    const forget = button('Forget', dialog);
    expect(forget.dataset.variant).toBe('danger');
    act(() => boxes[0]!.click());
    expect(forget.disabled).toBe(true);
    act(() => boxes[0]!.click());
    await act(async () => { forget.click(); });
    expect(onForget).toHaveBeenCalledWith(['linux-test'], false);
    const alert = dialog.querySelector('[role="alert"]') as HTMLElement;
    expect(alert.textContent).toBe('It is connected again, so it was not forgotten.');
    expect(alert.className).toContain('text-danger');
  });
});

// ADR-0019 Amendment A (t-645): the update dialog is frozen when it is opened, so it lives through the machine's restart (offline, back
// on the new version) and a put-back, and closes only when the person closes it.
describe('updating a machine from Maintenance', () => {
  let host: HTMLElement;
  let root: Root;
  beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
  afterEach(() => { act(() => root.unmount()); host.remove(); document.body.innerHTML = ''; });
  const settle = async () => { await act(async () => { await new Promise((r) => setTimeout(r, 0)); }); };
  const strip = (s: string | null | undefined) => (s ?? '').replace(/[⁨⁩]/g, '');
  const target = 'aarch64-apple-darwin';
  const release = (version: string) => ({
    version, channel: 'stable', manifest: new TextEncoder().encode(`{"version":"${version}"}\n`),
    targets: [{ target, file: `agora-${target}`, size: 3, sha256: 'a'.repeat(64) }],
  });
  const mac = (over: Partial<MachineModel> = {}): MachineModel => ({
    id: 'mac', name: 'mac', os: 'macos', online: true, agentsRunning: 1, lastSeenMs: NOW, build: '0.3.49', takesUpdates: true,
    releaseTarget: target, updateChannel: 'stable', ...over,
  });
  const show = (m: MachineModel, updates: UpdateActions, focus: string | null = m.id) =>
    act(() => root.render(<NetworkView now={NOW} machines={[m]} agents={[]} hubName="h" focus={focus ?? undefined} updates={updates} />));
  const open = async () => {
    const item = () => [...host.querySelectorAll<HTMLButtonElement>('#machine-mac button')]
      .find((button) => strip(button.textContent) === 'Update to 0.3.50');
    for (let i = 0; i < 100 && !item(); i++) await settle();
    expect(item()).toBeDefined();
    act(() => item()!.click());
    await settle();
  };
  const dialog = () => document.querySelector('[role="alertdialog"]');
  const confirm = () => [...(dialog()?.querySelectorAll('button') ?? [])].find((b) => strip(b.textContent) === 'Update to 0.3.50');
  const close = () => [...(dialog()?.querySelectorAll('button') ?? [])].find((b) => strip(b.textContent) === 'Close') as HTMLButtonElement;

  it('stays open through the restart, shows the new version, and closes only when closed', async () => {
    const update = vi.fn(async (_node: string) => {});
    const updates: UpdateActions = { releases: async () => ({ releases: [release('0.3.50')], hubVersion: '0.3.50' }), update };
    show(mac({ update: { version: '0.3.50', stage: 'put_back', code: '', atMs: 5 } }), updates); // an earlier attempt's word
    await settle();
    await open();
    expect(strip(dialog()?.textContent)).toContain('Update mac to 0.3.50');
    await act(async () => { confirm()!.click(); });
    await settle();
    expect(update).toHaveBeenCalledWith('mac', expect.objectContaining({ version: '0.3.50' }));
    expect(strip(dialog()?.textContent)).toContain('The machine is checking the update'); // not the earlier put-back
    show(mac({ online: false, update: { version: '0.3.50', stage: 'restarting', code: '', atMs: 9 } }), updates);
    await settle();
    expect(strip(dialog()?.textContent)).toContain('Restarting Agora on the machine with the new version');
    show(mac({ build: '0.3.50', update: { version: '0.3.50', stage: 'done', code: '', atMs: 12 } }), updates);
    await settle();
    expect(strip(dialog()?.textContent)).toContain('The machine runs 0.3.50 now.');
    act(() => close().click());
    expect(dialog()).toBeNull();
  });

  // ADR-0019 Amendment C, C0 (t-5509): a hub that keeps no release offers nothing, and Machines says why and what to enter.
  it('says when your Agora keeps no release, and not when it keeps one', async () => {
    const note = () => host.querySelector('.machines-updates-none');
    show(mac(), { releases: async () => ({ releases: [], hubVersion: '0.3.50' }), update: async () => {} }, null);
    for (let i = 0; i < 100 && !note(); i++) await settle();
    expect(strip(note()?.textContent)).toContain("Machines can't be updated from here");
    expect(note()?.querySelector('code')?.textContent).toBe('agora update');
    show(mac({ build: '0.3.48' }), { releases: async () => ({ releases: [release('0.3.50')], hubVersion: '0.3.50' }), update: async () => {} }, null);
    for (let i = 0; i < 100 && note(); i++) await settle();
    expect(note()).toBeNull();
    // A window the hub does not answer (not its owner) says nothing.
    show(mac({ build: '0.3.47' }), { releases: async () => { throw { code: 'auth.forbidden' }; }, update: async () => {} }, null);
    await settle();
    expect(note()).toBeNull();
  });

  // t-19033: drawn only after the hub's answer, the line pushed every row down each time Machines was opened.
  it('opened again, draws what the hub offered last at once, and nothing of another connection', async () => {
    const note = () => host.querySelector('.machines-updates-none');
    const again = (updates: UpdateActions, m = mac()) => { act(() => root.unmount()); root = createRoot(host); show(m, updates, null); };
    let answer: () => ReturnType<UpdateActions['releases']> = async () => ({ releases: [], hubVersion: '0.3.50' });
    const updates: UpdateActions = { releases: () => answer(), update: async () => {} };
    show(mac(), updates, null);
    expect(note()).toBeNull();
    for (let i = 0; i < 100 && !note(); i++) await settle();
    answer = () => new Promise(() => {});
    again(updates);
    expect(note()).not.toBeNull();
    again(updates, mac({ build: '0.3.44' })); // nothing kept is nothing for any machine
    expect(note()).not.toBeNull();
    again({ ...updates });
    expect(note()).toBeNull();
    // It is asked anew each time, and a refusal is not remembered.
    answer = async () => { throw { code: 'auth.forbidden' }; };
    again(updates);
    for (let i = 0; i < 100 && note(); i++) await settle();
    expect(note()).toBeNull();
    answer = () => new Promise(() => {});
    again(updates);
    expect(note()).toBeNull();
  });

  it('knows at its first look from the list the window read at its start that nothing is kept', () => {
    const updates: UpdateActions = { releases: () => new Promise(() => {}), update: async () => {} };
    try {
      setHubRelease({ list: async () => ({}), keep: async () => {} }, { hubVersion: '0.3.50', phase: 'idle', noneKept: true });
      show(mac(), updates, null);
      expect(host.querySelector('.machines-updates-none')).not.toBeNull();
      show(mac({ online: false }), updates, null); // no machine here could be updated
      expect(host.querySelector('.machines-updates-none')).toBeNull();
    } finally { setHubRelease(undefined); }
  });

  it('says no more that nothing is kept once "Get it" has kept a release, while the page stays open', async () => {
    const note = () => host.querySelector('.machines-updates-none');
    let kept: string[] = [];
    const list = async () => ({ releases: kept.map((v) => release(v)), hubVersion: '0.3.50' });
    const updates: UpdateActions = { releases: list, update: async () => {} };
    try {
      setHubRelease({ list, keep: async (version) => { kept = [version]; } }, { hubVersion: '0.3.50', available: '0.3.51', noneKept: true, phase: 'idle' });
      show(mac(), updates, null);
      for (let i = 0; i < 20; i++) await settle();
      expect(note()).not.toBeNull();
      await act(async () => { await keepRelease('0.3.51'); });
      for (let i = 0; i < 100 && note(); i++) await settle();
      expect(note()).toBeNull();
    } finally { setHubRelease(undefined); }
  });

  it('after a put-back it says so and never offers a fresh confirm by itself', async () => {
    const updates: UpdateActions = { releases: async () => ({ releases: [release('0.3.50')], hubVersion: '0.3.50' }), update: async () => {} };
    show(mac(), updates);
    await settle();
    await open();
    await act(async () => { confirm()!.click(); });
    await settle();
    show(mac({ online: false, update: { version: '0.3.50', stage: 'restarting', code: '', atMs: 9 } }), updates);
    await settle();
    show(mac({ update: { version: '0.3.50', stage: 'put_back', code: '', atMs: 20 } }), updates);
    await settle();
    expect(strip(dialog()?.textContent)).toContain('went back to the version it ran');
    expect(confirm()).toBeUndefined();
    act(() => close().click());
    await settle();
    expect(dialog()).toBeNull();
  });
});

// ADR-0019 Amendment A decision 8 (t-645 step 3): the whole fleet from the machines page, one machine at a time.
describe('updating the whole fleet from the machines page', () => {
  let host: HTMLElement;
  let root: Root;
  beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
  afterEach(() => { act(() => root.unmount()); host.remove(); document.body.innerHTML = ''; });
  const settle = async () => { await act(async () => { await new Promise((r) => setTimeout(r, 0)); }); };
  const strip = (s: string | null | undefined) => (s ?? '').replace(/[⁨⁩]/g, '');
  const target = 'x86_64-unknown-linux-gnu';
  const release = { version: '0.3.50', channel: 'stable', manifest: new TextEncoder().encode('{"version":"0.3.50"}\n'),
    targets: [{ target, file: `agora-${target}`, size: 3, sha256: 'a'.repeat(64) }] };
  const at = (id: string, over: Partial<MachineModel> = {}): MachineModel => ({
    id, name: id, os: 'linux', online: true, agentsRunning: 1, lastSeenMs: NOW, build: '0.3.49', takesUpdates: true,
    releaseTarget: target, updateChannel: 'stable', ...over,
  });
  const word = (stage: string, atMs: number, code = '') => ({ version: '0.3.50', stage, code, atMs });
  const button = (name: string) => [...document.querySelectorAll('button')].find((b) => strip(b.textContent) === name) as HTMLButtonElement | undefined;

  it('the button stands in its place, not yet to be pressed, while the offers are read; a refusal takes it away', async () => {
    const draw = (releases: UpdateActions['releases'], fleet: MachineModel[]) =>
      act(() => root.render(<NetworkView now={NOW} machines={fleet} agents={[]} hubName="h" updates={{ releases, update: async () => {} }} />));
    const list = async () => ({ releases: [release], hubVersion: '0.3.50' });
    try {
      setHubRelease({ list, keep: async () => {} }, { hubVersion: '0.3.50', kept: [release], phase: 'idle' });
      draw(list, [at('a'), at('b')]);
      expect(button('Update machines…')?.disabled).toBe(true);
      for (let i = 0; i < 100 && button('Update machines…')?.disabled; i++) await settle();
      expect(button('Update machines…')?.disabled).toBe(false);
      draw(async () => { throw new Error('refused'); }, [at('a'), at('b')]);
      for (let i = 0; i < 100 && button('Update machines…'); i++) await settle();
      expect(button('Update machines…')).toBeUndefined();
      draw(list, [at('c'), at('d', { build: '0.3.50' })]);
      expect(button('Update machines…')).toBeUndefined();
    } finally { setHubRelease(undefined); }
  });

  it('two machines update, the third fails, the fourth is never asked', async () => {
    const update = vi.fn(async (_node: string) => {});
    const updates: UpdateActions = { releases: async () => ({ releases: [release], hubVersion: '0.3.50' }), update };
    let fleet = ['m1', 'm2', 'm3', 'm4'].map((id) => at(id));
    const show = () => act(() => root.render(<NetworkView now={NOW} machines={fleet} agents={[]} hubName="h" updates={updates} />));
    const set = (id: string, over: Partial<MachineModel>) => { fleet = fleet.map((m) => (m.id === id ? { ...m, ...over } : m)); show(); };
    show();
    for (let i = 0; i < 100 && !button('Update machines…'); i++) await settle();
    act(() => button('Update machines…')!.click());
    await act(async () => { button('Update 4 machines')!.click(); });
    await settle();
    expect(update.mock.calls.map((c) => c[0])).toEqual(['m1']);
    // m1 restarts, comes back on 0.3.50 and says done: m2 is asked.
    set('m1', { online: false, update: word('restarting', 10) });
    await settle();
    expect(update).toHaveBeenCalledTimes(1);
    set('m1', { online: true, build: '0.3.50', update: word('done', 11) });
    await settle();
    expect(update.mock.calls.map((c) => c[0])).toEqual(['m1', 'm2']);
    set('m2', { build: '0.3.50', update: word('done', 12) });
    await settle();
    expect(update.mock.calls.map((c) => c[0])).toEqual(['m1', 'm2', 'm3']);
    // m3 puts it back: the run stops there, m4 is never asked.
    set('m3', { update: word('put_back', 13) });
    await settle();
    expect(update.mock.calls.map((c) => c[0])).toEqual(['m1', 'm2', 'm3']);
    const dialog = strip(document.querySelector('[role="alertdialog"]')?.textContent);
    expect(dialog).toContain('m3 did not update, so the machines after it were not asked.');
    expect(dialog).toContain('went back to the version it ran');
    expect(dialog).toContain('Not asked.');
    expect(dialog.match(/The machine runs 0\.3\.50 now\./g)).toHaveLength(2);
    act(() => button('Close')!.click());
    expect(document.querySelector('[role="alertdialog"]')).toBeNull();
  });

  // ADR-0019 Amendment C, C3c: "Update everything" only with a hub that can restart into the update for this window, and its machine
  // online and taking updates; it opens on the version the release line names.
  it('offers Update everything only when your Agora can restart into it and its machine takes updates', async () => {
    const base: UpdateActions = { releases: async () => ({ releases: [release], hubVersion: '0.3.49' }), update: async () => {} };
    const restart = { ...base, keep: async () => {}, restartHub: async () => '0.3.50' };
    act(() => setHubRelease({ list: async () => ({ hubVersion: '0.3.49' }), keep: async () => {} }, { hubVersion: '0.3.49', ready: '0.3.50', phase: 'idle' }));
    const show = (updates: UpdateActions, fleet: MachineModel[]) =>
      act(() => root.render(<NetworkView now={NOW} machines={fleet} agents={[]} hubName="h" updates={updates} />));
    const offered = () => !!document.querySelector('[data-release-everything]');
    show(base, [at('a-hub', { hubLocal: true }), at('b')]);
    expect(offered()).toBe(false);
    show(restart, [at('a-hub', { hubLocal: true, online: false }), at('b')]);
    expect(offered()).toBe(false);
    show(restart, [at('a-hub'), at('b')]);
    expect(offered()).toBe(false);
    show(restart, [at('a-hub', { hubLocal: true }), at('b')]);
    expect(offered()).toBe(true);
    act(() => document.querySelector<HTMLButtonElement>('[data-release-everything]')!.click());
    const dialog = strip(document.querySelector('[data-everything-dialog]')?.textContent);
    expect(dialog).toContain('Update everything to Agora 0.3.50');
    expect(dialog).toContain('a-hub 0.3.49 → 0.3.50');
    expect(dialog).toContain('Then 1 more machine: b.');
    act(() => setHubRelease(undefined));
  });

  it("takes the machine the hub marked as its own last, and says so on its row", async () => {
    const updates: UpdateActions = { releases: async () => ({ releases: [release], hubVersion: '0.3.50' }), update: async () => {} };
    const fleet = [at('a-hub', { hubLocal: true }), at('b'), at('c')];
    act(() => root.render(<NetworkView now={NOW} machines={fleet} agents={[]} hubName="h" updates={updates} />));
    for (let i = 0; i < 100 && !button('Update machines…'); i++) await settle();
    act(() => button('Update machines…')!.click());
    const rows = [...document.querySelectorAll('.fleet-update__row')].map((r) => strip(r.textContent).split(' ')[0]);
    expect(rows).toEqual(['b', 'c', 'a-hub']);
    expect(strip(document.querySelector('[role="alertdialog"]')?.textContent)).toContain('Runs your Agora, so it goes last');
  });
});

// t-645 step 4: the card says whether a machine updates itself, why not when that is set, and how its update by itself goes.
describe('a machine that updates itself, on its card', () => {
  const at = (over: Partial<MachineModel>): MachineModel => ({ id: 'm', name: 'm', os: 'linux', online: true, agentsRunning: 0, lastSeenMs: NOW, build: '0.3.50', ...over });
  const said = (over: Partial<MachineModel>) => {
    const html = renderToStaticMarkup(<NetworkView now={NOW} machines={[at(over)]} agents={[]} hubName="h" />);
    const start = html.indexOf('data-self-update');
    return start < 0 ? '' : text(html.slice(start, html.indexOf('</div></div>', start)));
  };
  it('says it updates itself, or why it does not, and nothing when it is not set', () => {
    expect(said({})).toBe('');
    expect(said({ updateAuto: 'off' })).toBe('');
    expect(said({ updateAuto: 'stable' })).toContain('Updates itself (Stable).');
    expect(said({ updateAuto: 'preview', updateAutoOff: 'channel' })).toContain('Set to update itself (Preview), but it does not: that is not the channel it follows.');
    expect(said({ updateAuto: 'stable', updateAutoOff: 'supervisor' })).toContain('Restart its service once');
    expect(said({ updateAuto: 'off', updateAutoOff: 'unreadable' })).toContain('its settings file could not be read');
  });
  it('follows its update by itself, and not one a person asked for', () => {
    const u = (stage: string, code = '') => ({ version: '0.3.51', stage, code, atMs: 1, byPolicy: true });
    expect(said({ updateAuto: 'stable', update: u('downloading') })).toContain('Updating itself to 0.3.51');
    expect(said({ updateAuto: 'stable', update: u('done') })).toContain('Updated itself to 0.3.51.');
    expect(said({ updateAuto: 'stable', update: u('put_back') })).toContain('did not start, so it went back');
    expect(said({ updateAuto: 'stable', update: u('refused', 'update.supervisor_too_old') })).toContain('It did not update itself to 0.3.51: The machine');
    expect(said({ update: { version: '0.3.51', stage: 'done', code: '', atMs: 1 } })).toBe('');
  });
});

describe('a machine page lists each agent once (t-11669 follow-up)', () => {
  beforeEach(() => setLanguage('en'));
  const reading = { cpuPermille: 120, memoryBytes: 2 ** 30, memoryPeakBytes: 2 ** 30, processes: 3, outliving: 0, children: [], atMs: NOW };
  // Without the gallery's jobs (t-12005): a job's row links its agent too, and this is about the lists of agents.
  const overview = (agents: typeof galleryMachineAgents) =>
    renderToStaticMarkup(<NetworkView now={NOW} machines={galleryMachines.map((m) => ({ ...m, jobs: undefined }))} agents={agents} hubName="localhost:7444" focus="blackview" part="overview" />);

  it('draws an agent that has a reading in the use table only, with its state and badge, and the rest in the list', () => {
    const [g1, g2] = galleryMachineAgents.filter((a) => a.machineId === 'blackview' || a.machine === 'blackview');
    const html = overview(galleryMachineAgents.map((a) => (a.id === g1!.id ? { ...a, resources: reading } : a)));
    const table = html.slice(html.indexOf('data-agent-use'), html.indexOf('</table>', html.indexOf('data-agent-use')));
    expect(table).toContain(g1!.name);
    expect(table).toMatch(/Needs you|Idle|Working|Done|Finished/);
    const outside = html.replace(table, '');
    expect(outside).not.toContain(`#/agent/${encodeURIComponent(g1!.id)}"`);
    expect(outside).toContain(`#/agent/${encodeURIComponent(g2!.id)}"`);
  });

  it('keeps the whole list when no agent has a reading', () => {
    const html = overview(galleryMachineAgents);
    expect(html).not.toContain('data-agent-use');
    for (const a of galleryMachineAgents.filter((x) => x.machineId === 'blackview' || x.machine === 'blackview')) expect(html).toContain(`#/agent/${encodeURIComponent(a.id)}"`);
  });
});
