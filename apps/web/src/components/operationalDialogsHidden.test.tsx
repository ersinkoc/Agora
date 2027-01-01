// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import { DeviceRequest } from './DeviceRequest';
import { DiffDialog } from './DiffDialog';
import { FilesDialog } from './FilesDialog';
import { HistoryDialog } from './HistoryDialog';
import { HubRecordCard } from './HubRecordCard';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); document.body.replaceChildren(); });

const agent = (over: Partial<AgentTileModel> = {}): AgentTileModel => ({
  id: 'n1/a1', name: 'clau\u3164de\u202e', accent: '#fff', machine: 'lap\u034ftop', workspace: 'wo\u2066rk', project: 'lo\u200bgin', branch: 'fi\ue000x', state: 'working', preview: '', ...over,
});
const shown = ['clau\\u{3164}de\\u{202e}', 'lap\\u{34f}top', 'wo\\u{2066}rk', 'lo\\u{200b}gin', 'fi\\u{e000}x'];
const dialogText = () => document.querySelector('[role=dialog]')?.textContent ?? '';

describe('operational dialog labels', () => {
  it('makes device request and machine names visible', () => {
    act(() => root.render(<DeviceRequest inline request={{ id: 'web-1', name: 'Fire\u3164fox\u202e', fingerprint: 'abcd' }} machines={[{ id: 'n1', name: 'lap\u034ftop\ue000' }]} onApprove={async () => true} onLater={() => {}} />));
    expect(dialogText()).toContain('Fire\\u{3164}fox\\u{202e}');
    expect(dialogText()).toContain('lap\\u{34f}top\\u{e000}');
  });

  it('makes the hub record\'s name and addresses visible, and confirms only on the owner\'s click (ADR-0086 step 2)', async () => {
    let confirmed = 0;
    act(() => root.render(<HubRecordCard inline draft={{ epoch: 1, serial: 1, hubName: 'black\u202eview', addresses: ['host\u200b.local:7443', 'host\u200b.local:7443'], caFingerprint: '9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08' }}
      onConfirm={async () => { confirmed++; return 'hub-record-failed-changed'; }} onLater={() => {}} />));
    expect(dialogText()).toContain('black\\u{202e}view');
    expect(dialogText()).toContain('host\\u{200b}.local:7443');
    expect(dialogText()).toContain('9F:86:D0:81');
    expect(confirmed).toBe(0);
    const confirm = () => [...document.querySelectorAll('button')].find((b) => b.textContent === 'Confirm');
    await act(async () => { confirm()?.click(); });
    expect(confirmed).toBe(1);
    expect(document.querySelector('[role=alert]')?.textContent).toBe('The address changed meanwhile. Check it again, then confirm.');
  });

  it('never signs a CA fingerprint that is not 64 hex digits, and shows it as it came', async () => {
    for (const fp of ['ab12', `${'9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08'.slice(0, 63)}\u200b`, '9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08'.toUpperCase(), ` 9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08`]) {
      let confirmed = 0;
      act(() => root.render(<HubRecordCard inline draft={{ epoch: 1, serial: 1, hubName: 'blackview', addresses: ['a:1'], caFingerprint: fp }}
        onConfirm={async () => { confirmed++; return undefined; }} onLater={() => {}} />));
      expect(dialogText()).not.toContain('9F:86');
      await act(async () => { [...document.querySelectorAll('button')].find((b) => b.textContent === 'Confirm')?.click(); });
      expect(confirmed, fp).toBe(0);
      expect(document.querySelector('[role=alert]')?.textContent).toBe('This certificate fingerprint is not a valid one, so nothing was confirmed.');
    }
    expect(dialogText()).toContain('9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08');
  });

  it('says plainly that automatic take-over stays on, with its end, when the record carries a list (ADR-0086 Amendment E)', () => {
    const fp = '9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08';
    act(() => root.render(<HubRecordCard inline draft={{ epoch: 1, serial: 2, hubName: 'blackview', addresses: ['a:1'], caFingerprint: fp }}
      onConfirm={async () => undefined} onLater={() => {}} />));
    expect(document.querySelector('[data-takeover-stays]')).toBeNull();
    act(() => root.render(<HubRecordCard inline draft={{ epoch: 1, serial: 2, hubName: 'blackview', addresses: ['a:1'], caFingerprint: fp,
      takeoverHubNodeId: 'blackview', autoTakeoverUntilMs: Date.now() + 7 * 86_400_000, takeoverMembers: [{ nodeId: 'gmktec', candidate: true }, { nodeId: 'white' }] }}
      onConfirm={async () => undefined} onLater={() => {}} />));
    const line = document.querySelector('[data-takeover-stays]')?.textContent ?? '';
    expect(line).toContain('2 machines on its list can still take over by themselves until');
    expect(line).toContain('Confirming signs that too.');
  });

  it('says plainly when the certificate or the epoch changed, and only then', () => {
    const current = { groupId: 'g', epoch: 1, serial: 3, hubName: 'blackview', addresses: ['a:1'], caFingerprint: '9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08' };
    const shows = (draft: typeof current) => {
      act(() => root.render(<HubRecordCard inline current={current} draft={draft} onConfirm={async () => undefined} onLater={() => {}} />));
      return [!!document.querySelector('[data-ca-changed]'), !!document.querySelector('[data-epoch-changed]'), dialogText().includes('(changed)')];
    };
    expect(shows({ ...current, serial: 4, addresses: ['b:2'] })).toEqual([false, false, false]);
    expect(shows({ ...current, serial: 4, caFingerprint: '60303ae22b998861bce3b28f33eec1be758a213c86c93c076dbe9f558c11c752' })).toEqual([true, false, true]);
    expect(shows({ ...current, epoch: 2, serial: 1 })).toEqual([false, true, false]);
    act(() => root.render(<HubRecordCard inline draft={current} onConfirm={async () => undefined} onLater={() => {}} />));
    expect(document.querySelector('[data-ca-changed]')).toBeNull();
    expect(dialogText()).toContain('Your machines will use this');
  });

  it('drops stale confirm failure and busy state when the draft changes', async () => {
    const fp = '9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08';
    const d1 = { epoch: 1, serial: 1, hubName: 'hub', addresses: ['a:1'], caFingerprint: fp };
    const d2 = { epoch: 1, serial: 2, hubName: 'hub', addresses: ['a:1'], caFingerprint: fp };
    let resolveConfirm!: (v: string | undefined) => void;
    const slowConfirm = () => new Promise<string | undefined>((r) => { resolveConfirm = r; });
    act(() => root.render(<HubRecordCard inline draft={d1} onConfirm={slowConfirm} onLater={() => {}} />));
    await act(async () => { (document.querySelectorAll('button')[1] as HTMLButtonElement).click(); });
    expect((document.querySelectorAll('button')[1] as HTMLButtonElement).disabled).toBe(true);

    let called = 0;
    const confirm2 = async () => { called += 1; return undefined; };
    act(() => root.render(<HubRecordCard inline draft={d2} onConfirm={confirm2} onLater={() => {}} />));
    expect((document.querySelectorAll('button')[1] as HTMLButtonElement).disabled).toBe(false);

    await act(async () => { resolveConfirm('hub-record-failed'); });
    expect(document.querySelector('[role="alert"]')).toBeNull();

    await act(async () => { (document.querySelectorAll('button')[1] as HTMLButtonElement).click(); });
    expect(called).toBe(1);
  });

  it('verifies device labels across format, control, and supplementary private-use characters', () => {
    for (const [char, escaped] of [['\u200d', '\\u{200d}'], ['\u0085', '\\u{85}'], ['\u{f0000}', '\\u{f0000}']] as const) {
      const machines = [{ id: `raw${char}id`, name: `ma${char}chine` }];
      act(() => root.render(<DeviceRequest inline request={{ id: 'web-1', name: `de${char}vice`, fingerprint: 'abcd' }} machines={machines} onApprove={async () => true} onLater={() => {}} />));
      expect(dialogText()).toContain(`de${escaped}vice`);
      expect(dialogText()).toContain(`ma${escaped}chine`);
      expect(machines[0]?.id).toBe(`raw${char}id`);
    }
  });

  it('makes Files dialog agent and location labels visible', () => {
    act(() => root.render(<FilesDialog agent={agent()} files={{ list: () => new Promise(() => {}), read: () => new Promise(() => {}) }} onClose={() => {}} />));
    for (const text of [shown[0], shown[1], shown[3], shown[4]]) expect(dialogText()).toContain(text);
  });

  it('verifies Files labels across isolate, control, and supplementary private-use characters', () => {
    for (const [char, escaped] of [['\u2066', '\\u{2066}'], ['\u0001', '\\u{1}'], ['\u{f0000}', '\\u{f0000}']] as const) {
      act(() => root.render(<FilesDialog agent={agent({ name: `co${char}dex`, machine: `ma${char}chine`, project: `pro${char}ject`, branch: `br${char}anch` })} files={{ list: () => new Promise(() => {}), read: () => new Promise(() => {}) }} onClose={() => {}} />));
      for (const [start, end] of [['co', 'dex'], ['ma', 'chine'], ['pro', 'ject'], ['br', 'anch']] as const) expect(dialogText()).toContain(`${start}${escaped}${end}`);
    }
  });

  it('makes History dialog agent and location labels visible', () => {
    act(() => root.render(<HistoryDialog agent={agent()} load={() => new Promise(() => {})} onClose={() => {}} />));
    for (const text of shown.slice(0, 3)) expect(dialogText()).toContain(text);
  });

  it('verifies History labels across format, control, and supplementary private-use characters', () => {
    for (const [char, escaped] of [['\u200b', '\\u{200b}'], ['\u0007', '\\u{7}'], ['\u{f0000}', '\\u{f0000}']] as const) {
      act(() => root.render(<HistoryDialog agent={agent({ name: `co${char}dex`, machine: `ma${char}chine`, workspace: `wo${char}rk` })} load={() => new Promise(() => {})} onClose={() => {}} />));
      for (const [start, end] of [['co', 'dex'], ['ma', 'chine'], ['wo', 'rk']] as const) expect(dialogText()).toContain(`${start}${escaped}${end}`);
    }
  });

  it('makes Changes dialog agent and location labels visible', () => {
    act(() => root.render(<DiffDialog agent={agent()} load={() => new Promise(() => {})} onClose={() => {}} />));
    for (const text of [shown[0], shown[1], shown[3], shown[4]]) expect(dialogText()).toContain(text);
  });

  it('verifies Changes labels across format, control, and supplementary private-use characters', () => {
    for (const [char, escaped] of [['\u2069', '\\u{2069}'], ['\u0085', '\\u{85}'], ['\u{f0000}', '\\u{f0000}']] as const) {
      act(() => root.render(<DiffDialog agent={agent({ name: `co${char}dex`, machine: `ma${char}chine`, project: `pro${char}ject`, branch: `br${char}anch` })} load={() => new Promise(() => {})} onClose={() => {}} />));
      for (const [start, end] of [['co', 'dex'], ['ma', 'chine'], ['pro', 'ject'], ['br', 'anch']] as const) expect(dialogText()).toContain(`${start}${escaped}${end}`);
    }
  });
});
