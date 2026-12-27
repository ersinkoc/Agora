// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { useDemoNavigation } from './demoNavigation';
import { useHash } from './shell/nav';

function Probe({ offline }: { offline: boolean }) {
  const [address] = useHash();
  const demo = useDemoNavigation(offline && address === '#/demo');
  return <>
    <output>{demo?.page ?? address}</output>
    <a href="#/agents"><span>Agents</span></a>
    <button onClick={() => demo?.go('#/agent/sample')}>Agent</button>
  </>;
}

describe('the signed-out demo', () => {
  let host: HTMLDivElement, root: Root;
  const page = () => host.querySelector('output')!.textContent;
  beforeEach(() => {
    history.replaceState(null, '', '#/demo');
    host = document.body.appendChild(document.createElement('div'));
    root = createRoot(host);
    act(() => root.render(<Probe offline />));
  });
  afterEach(() => {
    act(() => root.unmount());
    host.remove();
    history.replaceState(null, '', '/');
  });

  it('keeps links and actions inside the sample, including Back', async () => {
    act(() => host.querySelector('span')!.click());
    expect(page()).toBe('#/agents');
    act(() => host.querySelector('button')!.click());
    expect(page()).toBe('#/agent/sample');
    expect(location.hash).toBe('#/demo');
    await act(async () => new Promise<void>(resolve => {
      window.addEventListener('popstate', () => resolve(), { once: true });
      history.back();
    }));
    expect(page()).toBe('#/agents');
  });

  it('ignores a sample entry after leaving the demo or connecting', () => {
    act(() => host.querySelector('span')!.click());
    act(() => root.render(<Probe offline={false} />));
    expect(page()).toBe('#/demo');
    act(() => {
      history.replaceState({ demoPage: '#/agents' }, '', '#/machines');
      window.dispatchEvent(new HashChangeEvent('hashchange'));
      root.render(<Probe offline />);
    });
    expect(page()).toBe('#/machines');
  });

  it.each(['#/device', '#/settings', '#/clipboard', '#/preview', '#/approvals/x', '#/unknown'])('does not turn %s into a demo screen', hash => {
    history.replaceState({ demoPage: hash }, '', '#/demo');
    act(() => { window.dispatchEvent(new PopStateEvent('popstate')); });
    expect(page()).toBe('#/demo');
    const link = host.querySelector('a')!;
    link.setAttribute('href', hash);
    let taken: boolean | undefined;
    window.addEventListener('click', event => {
      taken = event.defaultPrevented;
      event.preventDefault();
    }, { once: true });
    act(() => link.click());
    expect(taken).toBe(false);
  });
});
