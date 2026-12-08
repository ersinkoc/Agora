// @vitest-environment jsdom
// The phone's full request card draws an edit as its lines, as Needs you's frame does (t-4362 (a)'s follow-up): the file, how many lines
// it adds and removes, then the removed and added lines, read from the request's own input only (`editDiff`), with the input as it came
// one tap away. An input that is not one edit tool's whole shape, a cut one, or a request that is not an edit is shown as it came.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import type { ApprovalModel } from '../net/view';
import { PhoneHome } from './Phone';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
vi.mock('../terminal/TerminalView', () => ({ TerminalView: () => null }));

const agent: AgentTileModel = { id: 'n1/a', name: 'claude · teal', accent: 'var(--agent-teal)', kind: 'claude', machine: 'laptop', machineId: 'n1', workspace: 'w', project: 'login-fix', state: 'needs-you', preview: '' };
const machines = [{ id: 'n1', name: 'laptop', os: 'linux', online: true, agentsRunning: 1, lastSeenMs: 0 }];
const edit = JSON.stringify({ file_path: 'src/auth.rs', old_string: 'let token = req.header("x-token")?;', new_string: 'let token = req.cookie("session")?;' });
const ask = (over: Partial<ApprovalModel>): ApprovalModel =>
  ({ id: 'n1/p1', node: 'n1', localId: 'p1', agentId: 'n1/a', agentName: 'claude · teal', machineName: 'laptop', action: 'Edit', detail: edit, expiresAtMs: 0, ...over });

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });

const draw = (x: ApprovalModel) => act(() => root.render(
  <PhoneHome view="needs" agents={[agent]} machines={machines} approvals={[x]} onResolve={() => true} link="live" onOpen={() => {}} />));
const card = () => host.querySelector('.phone-req') as HTMLElement;

describe('the phone\'s request card draws an edit as its lines (t-4362 (a) follow-up)', () => {
  it('shows the file and the lines it removes and adds, from its own input, with the input as it came one tap away', () => {
    draw(ask({}));
    const diff = card().querySelector('[data-edit-diff]');
    expect(diff?.querySelector('figcaption')?.textContent).toContain('src/auth.rs');
    expect(diff?.textContent).toContain('1 line added, 1 removed');
    const lines = [...(diff?.querySelectorAll('[data-line]') ?? [])].map((l) => `${l.getAttribute('data-line')} ${l.lastElementChild?.textContent}`);
    expect(lines).toEqual(['del let token = req.header("x-token")?;', 'add let token = req.cookie("session")?;']);
    const full = card().querySelector('details');
    expect(full?.hasAttribute('open')).toBe(false);
    expect(full?.textContent).toContain('new_string');
    // The input as it came is only inside that fold.
    expect([...card().querySelectorAll('.phone-card__detail')].map((d) => d.closest('details'))).toEqual([full]);
    // Above the answers, in the card they belong to.
    const allow = [...card().querySelectorAll('button')].find((b) => b.textContent === 'Allow');
    expect(diff?.compareDocumentPosition(allow as Node)).toBe(Node.DOCUMENT_POSITION_FOLLOWING);
  });

  it('shows the input as it came for a shape it does not know, a cut input, or a request that is not an edit', () => {
    for (const x of [
      ask({ detail: JSON.stringify({ ...JSON.parse(edit), note: 'and b.rs' }) }),
      ask({ detail: `${edit.slice(0, 40)}…` }),
      ask({ action: 'run_command', detail: edit }),
    ]) {
      draw(x);
      expect(card().querySelector('[data-edit-diff]')).toBeNull();
      expect(card().querySelector('.phone-card__detail')?.textContent).toBe(x.detail);
    }
  });
});
