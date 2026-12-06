// @vitest-environment jsdom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { describe, expect, it } from 'vitest';
import { setLanguage } from '../i18n';
import { MessageRoute, routeNameParts } from './ChangeList';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

// Office round 5: a message row's route shortens each name's kind and keeps the colour word that tells two agents of one kind apart.
describe('a message route on one line', () => {
  it('splits a name at its last " · ", and leaves a name without one whole', () => {
    expect(routeNameParts('acp-chat · amber')).toEqual(['acp-chat', '· amber']);
    expect(routeNameParts('shell · rose 2')).toEqual(['shell', '· rose 2']);
    expect(routeNameParts('a · b · c')).toEqual(['a · b', '· c']);
    expect(routeNameParts('release-bot')).toEqual(['release-bot', '']);
    expect(routeNameParts(' · x')).toEqual([' · x', '']);
  });

  it('draws the names with their colour words kept, and says the whole route to a reader', () => {
    setLanguage('en');
    const host = document.createElement('div');
    const root = createRoot(host);
    act(() => root.render(<MessageRoute from="acp-chat · mint" to="acp-chat · amber" />));
    const route = host.querySelector('.office-change-route')!;
    expect(route.getAttribute('title')).toBe('acp-chat · mint → acp-chat · amber');
    expect(route.querySelector('.sr-only')?.textContent).toBe('acp-chat · mint → acp-chat · amber');
    expect([...route.querySelectorAll('.office-route-tail')].map((x) => x.textContent)).toEqual(['· mint', '· amber']);
    expect(route.querySelector('.office-route-names')?.getAttribute('aria-hidden')).toBe('true');
    act(() => root.unmount());
  });
});
