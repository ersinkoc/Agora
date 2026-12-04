// @vitest-environment jsdom
// Real-machine run 2026-12-03 (RM-24): Activity showed a refusal as its raw code, "Selected a folder | rm-two |
// approval.signature_invalid". A code is now shown in the words errors.ftl has for it, the code as its tooltip.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { setLanguage } from '../i18n';
import type { AuditRow } from '../net/audit';
import { errorText } from '../net/errorText';
import { AuditPage } from './AuditPage';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); setLanguage('en'); });

const row = (id: number, outcome: string, over: Partial<AuditRow> = {}): AuditRow => ({ id, atMs: 1, who: 'owner', session: '', action: 'DirectoryInspect', node: 'rm-two', agentId: '', outcome, ...over });

describe('an Activity outcome', () => {
  it('is said in words, with the code as its tooltip', async () => {
    const rows = [row(1, 'approval.signature_invalid'), row(2, 'node.offline'), row(3, 'something.new'), row(4, 'ok')];
    await act(async () => { root.render(<AuditPage load={async () => ({ ok: true, rows })} onBack={() => {}} />); });
    await act(async () => { await new Promise((r) => setTimeout(r, 10)); }); // the page asks on a timer
    const items = [...host.querySelectorAll('li')];
    expect(items[0]?.textContent).toContain('Approval could not be verified.');
    expect(items[0]?.textContent).not.toContain('approval.signature_invalid');
    expect(items[0]?.querySelector('[title="approval.signature_invalid"]')).not.toBeNull();
    expect(items[1]?.textContent).toContain('Machine rm-two is not connected.');
    // A code this window has no words for stays as it came.
    expect(items[2]?.textContent).toContain('something.new');
    expect(items[3]?.textContent).toContain('Done');
  });

  // K18: a decision the machine reported is the same decision row with a quiet mark, said to be the machine's on hover.
  it('marks a late or machine-reported decision, in both languages', async () => {
    const dec = (id: number, outcome: string) => row(id, outcome, { action: 'approval.decision.edit', agentId: 'claude-1' });
    const rows = [dec(1, 'allowed_once:late'), dec(2, 'denied:machine'), dec(3, 'allowed_always'), row(4, 'ok:late'),
      { ...dec(5, 'allowed_once:machine'), who: '', device: 'web-77aa' }];
    const render = async () => {
      await act(async () => { root.render(<AuditPage load={async () => ({ ok: true, rows: [...rows] })} onBack={() => {}} />); });
      await act(async () => { await new Promise((r) => setTimeout(r, 10)); });
      return [...host.querySelectorAll('li')];
    };
    let items = await render();
    expect(items[0]?.textContent).toContain('Allowed once · late');
    expect(items[0]?.querySelector('[title="Reported by the machine after the request from here had failed"]')).not.toBeNull();
    expect(items[1]?.textContent).toContain('Denied · from the machine');
    expect(items[1]?.querySelector('[title^="Reported by the machine: decided there"]')).not.toBeNull();
    // The person of a reported decision is quieter than one who acted here.
    expect(items[0]?.querySelector('strong')).toBeNull();
    expect(items[2]?.querySelector('strong')?.textContent).toBe('owner');
    expect(items[2]?.textContent).toContain('Allowed always');
    expect(items[2]?.textContent).not.toContain('·');
    // A mark on anything but a decision outcome is not one.
    expect(items[3]?.textContent).toContain('ok:late');
    // An unknown signer device: the device the machine named, not a blank person.
    expect(items[4]?.querySelector('[title^="The device the machine named"]')?.textContent).toBe('web-77aa');
    act(() => root.unmount());
    root = createRoot(host);
    setLanguage('tr');
    items = await render();
    expect(items[0]?.textContent).toContain('Bir kez izin verildi · geç');
    expect(items[1]?.textContent).toContain('Reddedildi · makineden');
  });

  it('leaves out what a parameter it does not know would have said, in every language', () => {
    expect(errorText('approval.signature_invalid')).toBe('Approval could not be verified.');
    expect(errorText('auth.forbidden')).toBe('You are not allowed to do this.');
    expect(errorText('auth.forbidden', { action: 'agent.start' })).toBe('You are not allowed to do this (agent.start).');
    expect(errorText('no.such_code')).toBeUndefined();
    // Turkish puts the approval first: with no approval to name, the code is shown.
    setLanguage('tr');
    expect(errorText('approval.signature_invalid')).toBeUndefined();
    expect(errorText('auth.forbidden')).toBe('Bunu yapmaya izniniz yok.');
  });

  // Review of 08789c34b: "Is too large (limit:)", "Is in use by agent until", "Is not signed in on machine X".
  it('shows the code for a sentence that starts or ends on a value the row does not keep, and drops a bracket left with only its label', () => {
    expect(errorText('files.too_large')).toBeUndefined();
    expect(errorText('lease.held')).toBeUndefined();
    expect(errorText('agent.not_authenticated', { node_id: 'white' })).toBeUndefined();
    expect(errorText('node.resource_limit')).toBeUndefined(); // "Machine limit reached for." would be cut short
    expect(errorText('mesh.body_too_large')).toBe('The message is too large. Send a reference instead.');
    expect(errorText('mesh.too_many_refs')).toBe('Too many references.');
    expect(errorText('node.offline', { node_id: 'rm-two' })).toBe('Machine rm-two is not connected.');
  });
});
