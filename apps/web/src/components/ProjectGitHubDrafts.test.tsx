// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { agora } from '../gen/agora.js';
import { setLanguage, t } from '../i18n';
import { clearReloadDrafts } from '../net/reloadDrafts';
import type { CommandBody } from '../net/live';
import { ActionPreview, ProjectGitHubDrafts } from './ProjectGitHubDrafts';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const Op = agora.v1.GitHubActionOperation;
const Delivery = agora.v1.GitHubDeliveryState;

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); document.body.replaceChildren(); clearReloadDrafts(); });

const flush = () => act(async () => { for (let i = 0; i < 4; i++) await Promise.resolve(); });
const buttons = (text: string) => [...host.querySelectorAll('button')].filter((b) => b.textContent?.trim() === text);
const record = (draftId: string, operation: number, state: number, id: number): agora.v1.GitHubDraftDelivery.$Properties =>
  ({ draftId, number: 7, operation, delivery: { actionId: new Uint8Array(16).fill(id), state } });

describe('the GitHub action history (ADR-0143, t-3217)', () => {
  it('offers a check for every unconfirmed action, a review or comment as well as a close, and shows what GitHub showed', async () => {
    let review = Delivery.GIT_HUB_DELIVERY_STATE_UNKNOWN;
    const command = vi.fn(async (_node: string, body: CommandBody): Promise<agora.v1.CommandOk.$Properties> => {
      if (body.projectGithubDrafts) return { projectGithubDrafts: { drafts: [] } };
      if (body.githubActionStatuses?.checkActionId) review = Delivery.GIT_HUB_DELIVERY_STATE_OBSERVED;
      return { githubActionStatuses: { deliveries: [
        record('comment', Op.GIT_HUB_ACTION_OPERATION_ISSUE_COMMENT, Delivery.GIT_HUB_DELIVERY_STATE_COMPLETED, 1),
        record('review', Op.GIT_HUB_ACTION_OPERATION_PULL_APPROVE, review, 2),
        record('close', Op.GIT_HUB_ACTION_OPERATION_ISSUE_CLOSE, Delivery.GIT_HUB_DELIVERY_STATE_UNKNOWN, 3),
      ] } };
    });
    act(() => root.render(<ProjectGitHubDrafts scope={{ projectId: 'p', repositoryId: 1, bindingNodeId: 'n' }} command={command}
      canPrepare={false} canReadStatus onCloseEditor={() => {}} />));
    await flush();
    // The confirmed comment needs no check; the unconfirmed approval and close each get one.
    const checks = buttons(t('github-action-check-delivery'));
    expect(checks).toHaveLength(2);
    const approval = checks.find((b) => b.closest('li')?.textContent?.includes(t('github-action-approve')));
    act(() => approval!.click());
    await flush();
    const asked = command.mock.calls.map(([, body]) => body.githubActionStatuses?.checkActionId).filter(Boolean);
    expect(asked).toEqual([new Uint8Array(16).fill(2)]);
    expect(buttons(t('github-action-check-delivery'))).toHaveLength(1);
    expect(host.textContent).toContain(t('github-action-delivery-observed'));
  });

  it('offers no check where the window may not read GitHub', async () => {
    const command = vi.fn(async (_node: string, _body: CommandBody): Promise<agora.v1.CommandOk.$Properties> => ({ projectGithubDrafts: { drafts: [] } }));
    act(() => root.render(<ProjectGitHubDrafts scope={{ projectId: 'p', repositoryId: 1, bindingNodeId: 'n' }} command={command}
      canPrepare={false} canReadStatus={false} onCloseEditor={() => {}} />));
    await flush();
    expect(buttons(t('github-action-check-delivery'))).toHaveLength(0);
    expect(command.mock.calls.every(([, body]) => !body.githubActionStatuses)).toBe(true);
  });
});

describe('the GitHub action preview (ADR-0146, t-6185)', () => {
  const marker = '\n\n<!-- agora:receipt:v1:00112233445566778899aabbccddeeff -->';
  const action = (operation: number, text: string, receiptSuffix: string): agora.v1.GitHubPreparedAction.$Properties => ({
    repository: 'acme/shop', nodeId: 'n', appId: 3, providerRevision: 'r', receiptSuffix,
    input: { kind: agora.v1.GitHubItemKind.GIT_HUB_ITEM_KIND_ISSUE, number: 7, operation, text },
  });
  const show = (a: agora.v1.GitHubPreparedAction.$Properties) =>
    act(() => root.render(<ActionPreview action={a} onClose={() => {}} busy={false} />));

  it('shows the receipt marker as its own named line after the saved text', () => {
    show(action(Op.GIT_HUB_ACTION_OPERATION_ISSUE_COMMENT, `Fixed @sam${marker}`, marker));
    const receipt = host.querySelector('[data-github-receipt]');
    expect(receipt?.textContent).toContain(t('github-action-receipt'));
    expect(receipt?.querySelector('code')?.textContent).toBe('<!-- agora:receipt:v1:00112233445566778899aabbccddeeff -->');
    expect(host.querySelector('p[dir="auto"]')?.textContent).toBe('Fixed @sam');
    expect(host.textContent).toContain(t('github-action-mentions'));
  });

  it('shows an approval with no words as the marker alone', () => {
    show(action(Op.GIT_HUB_ACTION_OPERATION_PULL_APPROVE, marker, marker));
    expect(host.querySelector('[data-github-receipt]')).not.toBeNull();
    expect(host.querySelector('p[dir="auto"]')).toBeNull();
  });

  it('shows the text whole and no marker line when the machine added none', () => {
    show(action(Op.GIT_HUB_ACTION_OPERATION_ISSUE_COMMENT, 'Fixed', ''));
    expect(host.querySelector('[data-github-receipt]')).toBeNull();
    expect(host.querySelector('p[dir="auto"]')?.textContent).toBe('Fixed');
  });
});

describe('ProjectGitHubDrafts', () => {
  it('clears delivery history when project scope changes (F516990)', async () => {
    let resolveBStatus!: (r: unknown) => void;
    const command = vi.fn((_node: string, body: Record<string, unknown>) => {
      if ('projectGithubDrafts' in body) {
        return Promise.resolve({ projectGithubDrafts: { drafts: [] } });
      }
      const req = body.githubActionStatuses as { projectId: string };
      if (req.projectId === 'projA') {
        return Promise.resolve({
          githubActionStatuses: {
            deliveries: [{ draftId: 'd-A', number: 99, operation: Op.GIT_HUB_ACTION_OPERATION_ISSUE_COMMENT, delivery: { state: 1 } }],
          },
        });
      }
      return new Promise((r) => { resolveBStatus = r; });
    });

    await act(async () => {
      root.render(<ProjectGitHubDrafts scope={{ projectId: 'projA', repositoryId: 1, bindingNodeId: 'n1' }}
        command={command as never} canPrepare canReadStatus onCloseEditor={() => {}} />);
    });
    await vi.waitFor(() => expect(host.textContent).toContain('#99'));

    await act(async () => {
      root.render(<ProjectGitHubDrafts scope={{ projectId: 'projB', repositoryId: 2, bindingNodeId: 'n1' }}
        command={command as never} canPrepare canReadStatus onCloseEditor={() => {}} />);
    });
    expect(host.textContent).not.toContain('#99');

    resolveBStatus({ githubActionStatuses: { deliveries: [] } });
    await act(async () => { await Promise.resolve(); });
  });
});

describe('unfinished GitHub action text in this window', () => {
  const target = { number: 7, pull: true };
  const show = async (command: Parameters<typeof ProjectGitHubDrafts>[0]['command'], repositoryId = 1) => {
    await act(async () => root.render(<ProjectGitHubDrafts scope={{ projectId: 'p', repositoryId, bindingNodeId: 'n' }}
      command={command} target={target} canPrepare canReadStatus={false} onCloseEditor={() => root.render(null)} />));
  };
  const leave = () => act(() => root.render(null));
  const field = () => host.querySelector('textarea')!;
  const write = () => act(() => {
    Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')!.set!.call(field(), 'Check the title');
    field().dispatchEvent(new Event('input', { bubbles: true }));
  });
  const review = () => act(() => {
    const select = host.querySelector('select')!;
    select.value = String(Op.GIT_HUB_ACTION_OPERATION_PULL_COMMENT);
    select.dispatchEvent(new Event('change', { bubbles: true }));
  });
  it('only returns the words for the same repository, item and operation, never a request', async () => {
    const command = vi.fn(async (_: string, _body: CommandBody) => ({ projectGithubDrafts: { drafts: [] } }));
    await show(command);
    review();
    write();
    leave();
    await show(command, 2);
    review();
    expect(field().value).toBe('');
    await show(command);
    expect(field().value).toBe('');
    review();
    expect(field().value).toBe('Check the title');
    expect(command.mock.calls.every(([, body]) => body.projectGithubDrafts && !body.projectGithubDrafts.create)).toBe(true);
    act(() => buttons('Undo')[0]!.click());
    expect(field().value).toBe('');
    write();
    act(() => buttons('Cancel')[0]!.click());
    await show(command);
    review();
    expect(field().value).toBe('');
    write();
    clearReloadDrafts();
    leave();
    await show(command);
    review();
    expect(field().value).toBe('');
  });

  it.each(['saved', 'refused', 'unanswered'])('settles only the matching draft after leaving during Save (%s)', async outcome => {
    let finish!: () => void;
    const command = vi.fn(async (_: string, body: CommandBody) => {
      if (body.projectGithubDrafts?.create) await new Promise<void>((resolve, reject) => {
        finish = () => outcome === 'saved' ? resolve() : reject({ code: outcome === 'refused' ? 'auth.forbidden' : 'node.timeout' });
      });
      return { projectGithubDrafts: { drafts: [] } };
    });
    await show(command);
    review();
    write();
    act(() => buttons('Save draft')[0]!.click());
    leave();
    await act(async () => finish());
    await show(command);
    review();
    expect(field().value).toBe(outcome === 'saved' ? '' : 'Check the title');
    expect(host.textContent?.includes('may already be saved')).toBe(outcome === 'unanswered');
    expect(command.mock.calls.filter(([, body]) => body.projectGithubDrafts?.create)).toHaveLength(1);
    expect(command.mock.calls.every(([, body]) => !!body.projectGithubDrafts)).toBe(true);
  });
});
