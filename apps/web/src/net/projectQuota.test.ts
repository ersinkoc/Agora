// ADR-0156 slice 1 (t-2286): a project's plan limit settings in the owner's window: read, signed with this device over the shared bytes,
// sent to the hub, and its refusals said in their own words.
import { describe, expect, it, vi } from 'vitest';
import type { Device } from './approval';
import { CommandError } from './live';
import { projectQuotaAccess, projectQuotaFailureKey, quotaOf, typedRoutes } from './projectQuota';
import { projectMessage } from './quotaShare';

async function device(): Promise<Device> {
  const keys = await crypto.subtle.generateKey({ name: 'ECDSA', namedCurve: 'P-256' }, false, ['sign', 'verify']) as CryptoKeyPair;
  return { id: 'web-0011223344556677', keys } as Device;
}

describe('project plan limit settings', () => {
  it('reads what the hub keeps, nothing set as off with no routes', async () => {
    const command = vi.fn(async () => ({ projectQuotaSettings: { projectId: 'p1', share: true, routes: ['team-max'], signedAtMs: 1_796_480_000_000, signerDeviceId: 'web-1' } }));
    const access = projectQuotaAccess(command, await device());
    expect(await access.get('p1')).toEqual({ share: true, routes: ['team-max'], signedBy: 'web-1', signedAt: 1_796_480_000_000 });
    expect(command).toHaveBeenCalledWith('', { projectQuotaSettingsGet: { projectId: 'p1' } });
    expect(quotaOf(undefined)).toEqual({ share: false, routes: [], signedBy: '', signedAt: 0 });
    // An answer without the settings is not believed.
    await expect(projectQuotaAccess(vi.fn(async () => ({})), await device()).get('p1')).rejects.toEqual({ code: 'protocol.invalid_message' });
  });

  it('signs the whole setting with this device, routes sorted and without repeats, at the moment of the change', async () => {
    const d = await device();
    const command = vi.fn(async (_node: string, body: Record<string, unknown>) => {
      const s = body.projectQuotaSettingsSet as { routes: string[] };
      return { projectQuotaSettings: { share: true, routes: s.routes, signedAtMs: 1_796_480_000_000, signerDeviceId: d.id } };
    });
    const access = projectQuotaAccess(command, d, () => 1_796_480_000_000);
    expect(await access.set('p1', true, ['team-max', 'laptop/claude-code', 'team-max'])).toEqual({ share: true, routes: ['laptop/claude-code', 'team-max'], signedBy: d.id, signedAt: 1_796_480_000_000 });
    const [node, body] = command.mock.calls[0] as [string, { projectQuotaSettingsSet: Record<string, unknown> }];
    expect(node).toBe('');
    const sent = body.projectQuotaSettingsSet;
    expect(sent).toMatchObject({ projectId: 'p1', share: true, routes: ['laptop/claude-code', 'team-max'], signedAtMs: 1_796_480_000_000, signerDeviceId: d.id });
    const message = projectMessage('p1', true, ['laptop/claude-code', 'team-max'], 1_796_480_000_000, sent.nonce as string);
    expect(await crypto.subtle.verify({ name: 'ECDSA', hash: 'SHA-256' }, d.keys.publicKey, sent.signature as BufferSource, message as BufferSource)).toBe(true);
    // A route that is not one signs and sends nothing.
    await expect(access.set('p1', true, ['Team'])).rejects.toEqual({ code: 'quota.route_invalid' });
    expect(command).toHaveBeenCalledTimes(1);
  });

  it('says each refusal in its own words', () => {
    expect(projectQuotaFailureKey(new CommandError('approval.signature_invalid', { approval_id: 'quota_project' }))).toBe('project-quota-failed-untrusted');
    expect(projectQuotaFailureKey(new CommandError('protocol.invalid_message', { field: 'signed_at_ms' }))).toBe('project-quota-failed-changed');
    expect(projectQuotaFailureKey(new CommandError('protocol.invalid_message', { field: 'routes' }))).toBe('project-quota-failed');
    expect(projectQuotaFailureKey(new CommandError('auth.forbidden'))).toBe('project-quota-failed-forbidden');
    expect(projectQuotaFailureKey(undefined)).toBe('project-quota-failed');
  });

  it('reads typed routes separated by spaces or commas', () => {
    expect(typedRoutes(' team-max, laptop/claude-code  solo ')).toEqual(['team-max', 'laptop/claude-code', 'solo']);
    expect(typedRoutes('')).toEqual([]);
  });
});
