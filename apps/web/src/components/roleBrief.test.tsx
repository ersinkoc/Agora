// @vitest-environment jsdom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { renderToStaticMarkup } from 'react-dom/server';
import { expect, it, vi } from 'vitest';
import { TEAM_ROLES } from '../net/team';
import { rolePreset } from '../net/teamStart';
import { INSTRUCTION_MAX } from '../readyAgent/presets';
import { RoleBrief, withBrief } from './RoleBrief';

it.each(TEAM_ROLES)('offers a specialization and keeps the %s assignment separate', role => {
  expect(renderToStaticMarkup(<RoleBrief role={role} value="" change={() => {}} />)).toContain('aria-pressed');
  expect(withBrief(role, '')).toEqual(rolePreset(role));
  const edited = withBrief(role, 'Plan\u202e\n' + 'x'.repeat(3000));
  expect(edited?.role).toBe(role);
  expect(edited?.instruction).toContain(rolePreset(role)?.instruction + '\n\nPlan\n');
  expect(edited?.instruction.length).toBe(INSTRUCTION_MAX);
});

it('ignores rapid double-click on SavedBriefs load before re-render (F516927)', () => {
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  const host = document.createElement('div');
  document.body.append(host);
  const root = createRoot(host);
  const send = vi.fn(() => new Promise<never>(() => {}));
  act(() => {
    root.render(<RoleBrief role="developer" value="" change={() => {}} source={{ project: 'p1', node: 'n1', version: '1', send }} />);
  });
  const btn = host.querySelector('button') as HTMLButtonElement;
  act(() => {
    btn.click();
    btn.click();
  });
  expect(send).toHaveBeenCalledTimes(1);
  act(() => root.unmount());
  host.remove();
});
