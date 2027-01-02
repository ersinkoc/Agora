// @vitest-environment jsdom
// t-19032: a floating join request whose answers lie below its edge says that there is more; one on a page does not, as the page scrolls.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { PairRequest } from './PairRequest';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
let root: Root, host: HTMLElement, tell: ((inSight: boolean) => void) | undefined;
beforeEach(() => {
  tell = undefined;
  vi.stubGlobal('IntersectionObserver', class { constructor(cb: (e: { isIntersecting: boolean }[]) => void) { tell = (isIntersecting) => act(() => cb([{ isIntersecting }])); } observe() {} disconnect() {} });
  host = document.body.appendChild(document.createElement('div')); root = createRoot(host);
});
afterEach(() => { act(() => root.unmount()); host.remove(); vi.unstubAllGlobals(); });
const request = { id: 'p', kind: 'machine' as const, name: 'box', os: 'linux', address: '192.0.2.1', number: '123456' };
const draw = (where: object) => act(() => root.render(<PairRequest request={request} onAnswer={async () => 'sent' as never} {...where} />));
const said = () => !!host.querySelector('[data-more-below]');

it('floating: says so until its end was in sight', () => {
  draw({}); tell!(false); expect(said()).toBe(true); tell!(true); expect(said()).toBe(false);
});
it.each([['in a list', { inline: true }], ['on My machines', { wide: true }]])('%s: never', (_where, where) => {
  draw(where); tell?.(false); expect(said()).toBe(false);
});
