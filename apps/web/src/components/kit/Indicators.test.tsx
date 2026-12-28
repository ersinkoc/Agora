// @vitest-environment jsdom
import { renderToStaticMarkup } from 'react-dom/server';
import { beforeEach, expect, it } from 'vitest';
import { setLanguage } from '../../i18n';
import { Meter, Priority, Segments } from './Indicators';

beforeEach(() => setLanguage('en'));
function draw(view: React.ReactElement) {
  const host = document.createElement('div');
  host.innerHTML = renderToStaticMarkup(view);
  return host.firstElementChild!;
}

it.each([[0, null], [79, null], [80, 'high'], [100, 'high']] as const)('shows the number and level at %i percent', (percent, level) => {
  const el = draw(<Meter label="Disk" percent={percent} />);
  expect(el.getAttribute('aria-label')).toBe('Disk');
  expect(el.getAttribute('aria-valuenow')).toBe(String(percent));
  expect(el.querySelector('b')?.textContent).toBe(percent + '%');
  expect(el.querySelector('.kit-meter__fill')?.getAttribute('data-level')).toBe(level);
});

it('reserves red for a stop and says it in words too', () => {
  const el = draw(<Meter label="Memory" percent={110} stopped />);
  expect(el.querySelector('[data-level=stopped]')).not.toBeNull();
  expect(el.getAttribute('aria-valuetext')).toBe('100% · Stopped');
  setLanguage('tr');
  expect(draw(<Meter label="Disk" percent={46} />).querySelector('b')?.textContent).toBe('%46');
});

it('counts finished segments and keeps the number even for large totals', () => {
  const el = draw(<Segments label="Tasks" done={3} total={5} />);
  expect(el.querySelectorAll('.kit-segments > span')).toHaveLength(5);
  expect(el.querySelectorAll('[data-done]')).toHaveLength(3);
  expect(el.textContent).toContain('3/5');
  const many = draw(<Segments label="Tasks" done={999} total={1000} />);
  expect(many.textContent).toContain('999/1000');
  expect(many.querySelectorAll('.kit-segments > span')).toHaveLength(1);
});

it('shows priority in words beside the mark', () => {
  const high = draw(<Priority level={3} />);
  expect(high.querySelectorAll('[data-filled]')).toHaveLength(3);
  expect(high.textContent).toBe('High');
  setLanguage('tr');
  expect(draw(<Priority level={4} />).textContent).toBe('!Acil');
});
