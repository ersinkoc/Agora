// @vitest-environment jsdom
// t-6194: an approval answered from an untrusted device shows the trust message, command and fingerprint right on the request, and stays answerable.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { ApprovalModel } from '../net/view';
import { NeedsRequest } from '../shell/NeedsRequest';
import { ApprovalCard } from './ApprovalCard';
import { ApprovalTrustProvider, type TrustHintProps } from './TrustHint';
import { AnswerHoldsProvider } from './useAnswerGuard';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;

beforeEach(() => {
  setLanguage('en');
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});

afterEach(() => {
  act(() => root.unmount());
  document.body.replaceChildren();
  vi.useRealTimers();
});

const ask = (): ApprovalModel => ({
  id: 'n1/a1',
  node: 'n1',
  agentId: 'n1/ag1',
  agentName: 'codex · teal',
  machineName: 'blackview',
  action: 'Bash',
  localId: 'a1',
  detail: 'git status',
  expiresAtMs: Date.now() + 60_000,
});

const trustProps = (): TrustHintProps => ({
  machine: 'blackview',
  os: 'linux',
  fingerprint: '3056-9be6-7dda-831b-e490-dd0e',
});

describe('untrusted approval refusal on the request (t-6194)', () => {
  it('shows the trust message, command and fingerprint on ApprovalCard and keeps Allow answerable', async () => {
    vi.useFakeTimers();
    let trusted = false;
    const onResolve = vi.fn(async () => trusted);
    const map = new Map<string, TrustHintProps>([[ask().id, trustProps()]]);

    act(() => {
      root.render(
        <AnswerHoldsProvider listed={[ask().id]}>
          <ApprovalTrustProvider value={map}>
            <ApprovalCard approval={ask()} onResolve={onResolve} />
          </ApprovalTrustProvider>
        </AnswerHoldsProvider>,
      );
    });

    const box = host.querySelector('[data-approval-trust="n1/a1"]');
    expect(box).not.toBeNull();
    expect(box?.textContent).toContain("blackview doesn't trust this browser yet");
    expect(box?.textContent).toContain('agora node trust --from-hub');
    expect(box?.querySelector('[data-trust-fingerprint]')?.textContent).toBe('3056-9be6-7dda-831b-e490-dd0e');

    // Request stays answerable after trust.
    await act(async () => { vi.advanceTimersByTime(1000); });
    trusted = true;
    const allow = [...host.querySelectorAll<HTMLButtonElement>('button')].find((b) => b.textContent === 'Allow');
    expect(allow?.disabled).toBe(false);
    await act(async () => { allow?.click(); });
    expect(onResolve).toHaveBeenCalledWith(true);
  });

  it('shows the trust message, command and fingerprint on NeedsRequest', () => {
    const map = new Map<string, TrustHintProps>([[ask().id, trustProps()]]);
    act(() => {
      root.render(
        <ApprovalTrustProvider value={map}>
          <NeedsRequest approval={ask()} stale={false} onResolve={() => false} />
        </ApprovalTrustProvider>,
      );
    });
    const box = host.querySelector('[data-approval-trust="n1/a1"]');
    expect(box?.textContent).toContain("blackview doesn't trust this browser yet");
    expect(box?.textContent).toContain('agora node trust --from-hub');
    expect(box?.querySelector('[data-trust-fingerprint]')?.textContent).toBe('3056-9be6-7dda-831b-e490-dd0e');
  });
});
