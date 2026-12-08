// @vitest-environment jsdom
// t-4479 (R6-5, the round 5 close audit's gap 5): one way to say how long a request waited and how big an edit is. Needs you says
// "asked 8 min ago" and the edit's +/− counts; Home's request card and the phone's card say the same, the counts on the ask line.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import { attentionList } from '../net/fleet';
import type { ApprovalModel } from '../net/view';
import { PhoneHome } from '../phone/Phone';
import { AttentionQueue } from './FleetConsole';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
vi.mock('../terminal/TerminalView', () => ({ TerminalView: () => null }));

const NOW = Date.now();
const agent: AgentTileModel = { id: 'n1/a', name: 'claude · amber', accent: 'var(--agent-amber)', kind: 'claude', machine: 'laptop', machineId: 'n1', workspace: 'login-fix', project: 'login-fix', state: 'needs-you', since: NOW - 8 * 60_000, preview: '' };
const machines = [{ id: 'n1', name: 'laptop', os: 'linux', online: true, agentsRunning: 1, lastSeenMs: 0 }];
const edit = JSON.stringify({ file_path: 'src/auth.rs', old_string: 'let token = req.header("x-token")?;', new_string: 'let token = req.cookie("session")?;' });
const ask: ApprovalModel = { id: 'n1/p1', node: 'n1', localId: 'p1', agentId: 'n1/a', agentName: 'claude · amber', machineName: 'laptop', action: 'Edit', detail: edit, requestedAtMs: NOW - 8 * 60_000, expiresAtMs: 0 };

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });

describe('a request says its wait and its size the same way everywhere (t-4479)', () => {
  it('Home: "laptop · login-fix · asked 8 min ago", and the edit\'s counts on the ask line', () => {
    act(() => root.render(<AttentionQueue items={attentionList([ask], [agent])} machines={[]} now={NOW} onOpen={() => {}} onResolve={() => true} />));
    expect(host.querySelector('.fleet-ask .approval-req__where')?.textContent).toBe('laptop · login-fix · asked 8 min ago');
    const line = host.querySelector('.fleet-ask__what');
    expect(line?.querySelector('[aria-hidden]')?.textContent).toBe('+1 −1');
    expect(line?.querySelector('.sr-only')?.textContent).toBe('1 line added, 1 removed');
  });

  it('the phone: "laptop · asked 8 min ago"', () => {
    act(() => root.render(<PhoneHome view="needs" agents={[agent]} machines={machines} approvals={[ask]} onResolve={() => true} link="live" onOpen={() => {}} />));
    expect(host.querySelector('.phone-req .approval-req__where')?.textContent).toBe('laptop · asked 8 min ago');
  });

  it("the phone's Home starts with the request card, with no Needs you heading over it", () => {
    act(() => root.render(<PhoneHome view="home" agents={[agent]} machines={machines} approvals={[ask]} onResolve={() => true} link="live" onOpen={() => {}} />));
    expect([...host.querySelectorAll('.phone-section__title')].map((h) => h.textContent).filter((x) => /needs you/i.test(x ?? ''))).toEqual([]);
    expect(host.querySelector('.phone-section [id^="phone-ask-"]')).not.toBeNull();
  });
});
