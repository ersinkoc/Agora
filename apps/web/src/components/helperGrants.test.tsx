// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { t } from '../i18n';
import { HelperGrants, type HelperGrant } from './HelperGrants';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;

beforeEach(() => {
  host = document.createElement('div');
  document.body.appendChild(host);
  root = createRoot(host);
});

afterEach(async () => {
  await act(async () => { root.unmount(); });
  host.remove();
});

describe('HelperGrants', () => {
  // t-6495: a line names the kind as its machine does, the id until then, and keeps the id when the machine never says.
  it('shows the kind\'s name once its machine says it, and its id until then or when it does not', async () => {
    let name!: (n: string | undefined) => void;
    const offline = Promise.reject(new Error('offline'));
    offline.catch(() => {}); // the component's own handler comes later, after the list is read
    const grants: HelperGrant[] = [
      { id: 'g1', kind: 'claude-code', folder: '/a', remaining: 2, kindName: new Promise((r) => { name = r; }) },
      { id: 'g2', kind: 'codex', folder: '/b', remaining: 4, machine: 'beta', machineName: 'Beta', max: 6, kindName: offline },
    ];
    await act(async () => { root.render(<HelperGrants view="a" list={async () => grants} revoke={async () => {}} refresh={0} />); });
    const line = () => host.textContent ?? '';
    expect(line()).toContain(t('helper-grant-line', { count: 2, kind: 'claude-code' }));
    await act(async () => { name('Claude Code'); });
    expect(line()).toContain(t('helper-grant-line', { count: 2, kind: 'Claude Code' }));
    expect(line()).toContain(t('helper-grant-remote-line', { count: 6, kind: 'codex', machine: 'Beta', n: 4 }));
  });

  it('shows a kind\'s name as plain text, capped', async () => {
    const long = `Agent\u202e${'x'.repeat(80)}`;
    await act(async () => { root.render(<HelperGrants view="a" list={async () => [{ id: 'g1', kind: 'k', folder: '/a', remaining: 1, kindName: Promise.resolve(long) }]} revoke={async () => {}} refresh={0} />); });
    await act(async () => {});
    const text = host.textContent ?? '';
    expect(text).not.toContain('\u202e');
    expect(text).not.toContain('x'.repeat(41));
    expect(text).toContain('Agent');
  });

  it('ignores stale list() resolutions and rejections after props change', async () => {
    let resolveA!: (g: HelperGrant[]) => void;
    let rejectA!: (err: Error) => void;
    const listA1 = () => new Promise<HelperGrant[]>((r) => { resolveA = r; });
    const listA2 = () => new Promise<HelperGrant[]>((_, rej) => { rejectA = rej; });
    const listB = () => Promise.resolve([{ id: 'b1', kind: 'codex', folder: '/b-new', remaining: 1 }]);

    await act(async () => {
      root.render(<HelperGrants view="a" list={listA1} revoke={async () => {}} refresh={0} />);
    });
    await act(async () => {
      root.render(<HelperGrants view="a" list={listA2} revoke={async () => {}} refresh={1} />);
    });
    await act(async () => {
      root.render(<HelperGrants view="b" list={listB} revoke={async () => {}} refresh={2} />);
    });
    expect(host.textContent).toContain('/b-new');

    await act(async () => {
      resolveA([{ id: 'a1', kind: 'claude', folder: '/a-stale', remaining: 2 }]);
    });
    await act(async () => {
      rejectA(new Error('stale error'));
    });

    expect(host.textContent).toContain('/b-new');
    expect(host.textContent).not.toContain('/a-stale');
    expect(host.querySelector('[role="status"]')).toBeNull();
  });

  it('reads the list again after each of two revokes made in the same view', async () => {
    let server: HelperGrant[] = [
      { id: 'g1', kind: 'codex', folder: '/one', remaining: 1 },
      { id: 'g2', kind: 'codex', folder: '/two', remaining: 1 },
    ];
    const list = () => Promise.resolve(server.map((g) => ({ ...g })));
    const done = new Map<string, () => void>();
    const revoke = ({ id }: { id: string }) => new Promise<void>((r) => { done.set(id, () => { server = server.filter((g) => g.id !== id); r(); }); });
    await act(async () => { root.render(<HelperGrants view="a" list={list} revoke={revoke} refresh={0} />); });
    const buttons = () => Array.from(host.querySelectorAll('button'));
    expect(buttons()).toHaveLength(2);
    await act(async () => { buttons()[0]!.click(); buttons()[1]!.click(); });
    await act(async () => { done.get('g1')!(); });
    await act(async () => { done.get('g2')!(); });
    expect(host.textContent).not.toContain('/one');
    expect(host.textContent).not.toContain('/two');
  });

  it('reads the list again after a revoke that ends after a same-agent parent render with fresh wrappers', async () => {
    let server: HelperGrant[] = [{ id: 'g1', kind: 'codex', folder: '/one', remaining: 1 }];
    const read = () => Promise.resolve(server.map((g) => ({ ...g })));
    let finish!: () => void;
    const pending = () => new Promise<void>((r) => { finish = () => { server = []; r(); }; });
    // As the console does: new inline wrappers on every render of the same agent's pane.
    const render = () => root.render(<HelperGrants view="n1/a1" list={() => read()} revoke={() => pending()} refresh={0} />);
    await act(async () => { render(); });
    await act(async () => { host.querySelector('button')!.click(); });
    await act(async () => { render(); });
    await act(async () => { finish(); });
    expect(host.textContent).not.toContain('/one');
  });

  it('negative control: a revoke that ends after the view moved to another agent does nothing there', async () => {
    let finish!: () => void;
    let reads = 0;
    const listA = () => Promise.resolve([{ id: 'a1', kind: 'codex', folder: '/a', remaining: 1 }]);
    const listB = () => { reads++; return Promise.resolve([{ id: 'b1', kind: 'codex', folder: '/b', remaining: 1 }]); };
    await act(async () => { root.render(<HelperGrants view="a" list={listA} revoke={() => new Promise<void>((r) => { finish = r; })} refresh={0} />); });
    await act(async () => { host.querySelector('button')!.click(); });
    await act(async () => { root.render(<HelperGrants view="b" list={listB} revoke={async () => {}} refresh={0} />); });
    const before = reads;
    await act(async () => { finish(); });
    expect(reads).toBe(before);
    expect(host.textContent).toContain('/b');
  });
});

describe('a standing grant another machine gave', () => {
  it('names that machine and is revoked there', async () => {
    const revoked: string[] = [];
    const list = async () => [{ id: 'ap-7', kind: 'codex', folder: '/w', remaining: 4, machine: 'beta', machineName: 'Beta', max: 6 }];
    await act(async () => { root.render(<HelperGrants view="a" list={list} revoke={async (g) => { revoked.push(`${g.machine}/${g.id}`); }} refresh={0} />); });
    const line = host.querySelector('[data-remote-grant]');
    expect(line?.textContent).toContain('On Beta: up to 6 codex at a time without asking (4 free)');
    await act(async () => { host.querySelector<HTMLButtonElement>('button')?.click(); });
    expect(revoked).toEqual(['beta/ap-7']);
  });
});

describe('the standing grants a machine keeps', () => {
  it('say who may start what there, and are revoked there', async () => {
    const revoked: string[] = [];
    const list = async () => [{ id: 'ap-7', kind: '', folder: '/w', remaining: 6, machine: 'beta', max: 6, from: 'agent-3 on Mac' }];
    await act(async () => { root.render(<HelperGrants view="beta" list={list} revoke={async (g) => { revoked.push(`${g.machine}/${g.id}`); }} refresh={0} />); });
    expect(host.textContent).toContain('agent-3 on Mac may start up to 6 agents of any kind here at a time without asking (6 free)');
    await act(async () => { host.querySelector<HTMLButtonElement>('button')?.click(); });
    expect(revoked).toEqual(['beta/ap-7']);
  });
});

// t-5476: while the hub link is down the window cannot ask the machine; that is not a failure of the helpers. Nothing is read and no
// "Could not read or change" line shows; the last list stays, quietly, with Revoke disabled; back live, the list is read again. A
// failure while live keeps its line.
describe('while the hub link is down (t-5476)', () => {
  const g1: HelperGrant = { id: 'g1', kind: 'codex', folder: '/one', remaining: 1 };
  const failedLine = () => [...host.querySelectorAll('[role="status"]')].find((e) => e.textContent === t('helper-grants-failed'));
  const revokeButton = () => host.querySelector('button') as HTMLButtonElement | null;
  const settle = async () => { for (let i = 0; i < 3; i++) await act(async () => { await Promise.resolve(); }); };

  it('reads nothing and says nothing while offline, then reads once back live', async () => {
    let calls = 0;
    const list = () => { calls += 1; return calls === 1 ? Promise.resolve([g1]) : Promise.resolve([g1]); };
    await act(async () => { root.render(<HelperGrants view="a" list={list} revoke={async () => {}} refresh={0} live={false} />); });
    await settle();
    expect(calls).toBe(0);
    expect(failedLine()).toBeUndefined();
    await act(async () => { root.render(<HelperGrants view="a" list={list} revoke={async () => {}} refresh={0} live />); });
    await settle();
    expect(calls).toBe(1);
    expect(host.textContent).toContain('/one');
  });

  it('a read that fails while offline shows no line: the list the window cannot ask for is not a failure', async () => {
    await act(async () => { root.render(<HelperGrants view="a" list={() => Promise.reject(new Error('link down'))} revoke={async () => {}} refresh={0} live={false} />); });
    await settle();
    expect(failedLine()).toBeUndefined();
    expect(host.textContent).toBe('');
  });

  it('keeps the last list quietly with Revoke disabled, titled as the top bar\'s offline chip', async () => {
    const list = () => Promise.resolve([g1]);
    await act(async () => { root.render(<HelperGrants view="a" list={list} revoke={async () => {}} refresh={0} live />); });
    await settle();
    expect(revokeButton()!.disabled).toBe(false);
    await act(async () => { root.render(<HelperGrants view="a" list={() => Promise.reject(new Error('link down'))} revoke={async () => {}} refresh={1} live={false} />); });
    await settle();
    expect(host.textContent).toContain('/one');
    expect(revokeButton()!.disabled).toBe(true);
    expect(revokeButton()!.title).toBe(t('link-offline'));
    expect(failedLine()).toBeUndefined();
  });

  it('a read or a revoke in flight when the link drops, failing after, shows no line', async () => {
    let failRead!: () => void;
    let failRevoke!: () => void;
    let reads = 0;
    const list = () => (++reads === 1 ? Promise.resolve([g1]) : new Promise<HelperGrant[]>((_, rej) => { failRead = () => rej(new Error('link down')); }));
    const revoke = () => new Promise<void>((_, rej) => { failRevoke = () => rej(new Error('link down')); });
    await act(async () => { root.render(<HelperGrants view="a" list={list} revoke={revoke} refresh={0} live />); });
    await settle();
    await act(async () => { revokeButton()!.click(); });
    await act(async () => { root.render(<HelperGrants view="a" list={list} revoke={revoke} refresh={1} live />); });
    await settle();
    await act(async () => { root.render(<HelperGrants view="a" list={list} revoke={revoke} refresh={1} live={false} />); });
    await act(async () => { failRead(); failRevoke(); });
    await settle();
    expect(failedLine()).toBeUndefined();
    expect(host.textContent).toContain('/one');
  });

  it('a failure while live keeps its line (the control)', async () => {
    await act(async () => { root.render(<HelperGrants view="a" list={() => Promise.reject(new Error('refused'))} revoke={async () => {}} refresh={0} live />); });
    await settle();
    expect(failedLine()).toBeDefined();
  });
});
