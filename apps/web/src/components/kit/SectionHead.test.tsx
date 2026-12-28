// @vitest-environment jsdom
import { renderToStaticMarkup } from 'react-dom/server';
import { expect, it } from 'vitest';
import { Button } from './Button';
import { SectionHead, Tile } from './SectionHead';

it('names the section once and keeps the optional actions in reading order', () => {
  const host = document.createElement('div');
  host.innerHTML = renderToStaticMarkup(<SectionHead title="Review" level={3} hint="One task"
    tile={<Tile icon="folder" colour="sky" />} actions={[
      <Button key="back" variant="soft">Return</Button>, <Button key="yes" variant="tint">Accept</Button>,
    ]} />);
  expect(host.querySelector('h3')?.textContent).toBe('Review');
  expect(host.querySelector('[aria-hidden=true] svg')).toBeTruthy();
  expect(host.querySelector('p')?.textContent).toBe('One task');
  expect([...host.querySelectorAll('button')].map(b => [b.type, b.dataset.variant])).toEqual([['button', 'soft'], ['button', 'tint']]);
  host.innerHTML = renderToStaticMarkup(<SectionHead title="Tasks" />);
  expect(host.querySelector('h2')?.textContent).toBe('Tasks');
  expect(host.querySelector('svg,p,button')).toBeNull();
});
