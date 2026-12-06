// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { agora } from '../gen/agora.js';
import { setLanguage, t } from '../i18n';
import type { CommandBody } from '../net/live';
import { ProjectGitHubDrafts } from './ProjectGitHubDrafts';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const Op = agora.v1.GitHubActionOperation;
const Delivery = agora.v1.GitHubDeliveryState;

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); document.body.replaceChildren(); });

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
