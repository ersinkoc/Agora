// @vitest-environment jsdom
// t-2128 (ADR-0155 slice 2): the dialog that allows the leader: create and give for four hours by default, never the skip-permissions
// agents unless ticked, `move_on_quota` offered only where the writer acts on it and never ticked by default (ADR-0156 decision 10),
// and nothing to confirm without an action.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { setLanguage } from '../i18n';
import { PermissionDialog, type PermissionChoice } from './TeamPermission';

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
  host.remove();
  document.body.innerHTML = '';
});

const q = <T extends Element>(sel: string) => document.querySelector<T>(sel);
const click = (el: Element | null) => act(() => { (el as HTMLElement).click(); });

function show(props: Partial<Parameters<typeof PermissionDialog>[0]> = {}) {
  const chosen: PermissionChoice[] = [];
  let closed = 0;
  act(() => root.render(<PermissionDialog leader="lead name" busy={false} onConfirm={(c) => chosen.push(c)} onClose={() => { closed++; }} {...props} />));
  return { chosen, closed: () => closed };
}

describe('allowing the leader', () => {
  it('offers create and give for four hours by default, and never move_on_quota', () => {
    const { chosen } = show();
    expect(q('[data-team-dialog="permission"]')?.textContent).toContain('lead name');
    const boxes = [...document.querySelectorAll<HTMLInputElement>('[data-team-permission-action]')];
    expect(boxes.map((b) => [b.dataset.teamPermissionAction, b.checked])).toEqual([['create', true], ['give', true], ['take_back_stale', false]]);
    expect(q<HTMLSelectElement>('[data-team-permission-hours]')?.value).toBe('4');
    expect(q<HTMLInputElement>('[data-team-permission-skip]')?.checked).toBe(false);
    click(q('[data-team-permission-confirm]'));
    expect(chosen).toEqual([{ actions: ['create', 'give'], hours: 4, includeSkipPermissions: false }]);
  });

  it('sends what the owner chose, in the grant\'s order', () => {
    const { chosen } = show();
    click(q('[data-team-permission-action="create"]'));
    click(q('[data-team-permission-action="take_back_stale"]'));
    click(q('[data-team-permission-skip]'));
    const hours = q<HTMLSelectElement>('[data-team-permission-hours]')!;
    act(() => {
      const set = Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, 'value')!.set!;
      set.call(hours, '24');
      hours.dispatchEvent(new Event('change', { bubbles: true }));
    });
    click(q('[data-team-permission-confirm]'));
    expect(chosen).toEqual([{ actions: ['give', 'take_back_stale'], hours: 24, includeSkipPermissions: true }]);
  });

  it('has nothing to confirm without an action', () => {
    show();
    click(q('[data-team-permission-action="create"]'));
    click(q('[data-team-permission-action="give"]'));
    expect(q<HTMLButtonElement>('[data-team-permission-confirm]')?.disabled).toBe(true);
  });

  it('renews with what the leader may do now, but never re-ticks an action it does not offer', () => {
    const { chosen } = show({ initial: { actions: ['give', 'move_on_quota'], includeSkipPermissions: true } });
    expect(q('[data-team-dialog="permission"]')?.textContent).toContain('Renew');
    click(q('[data-team-permission-confirm]'));
    expect(chosen).toEqual([{ actions: ['give'], hours: 4, includeSkipPermissions: true }]);
  });

  it('offers move_on_quota on its own row, unticked, only where the board\'s writer acts on it', () => {
    const { chosen } = show({ moveOnQuota: true });
    const boxes = [...document.querySelectorAll<HTMLInputElement>('[data-team-permission-action]')];
    expect(boxes.map((b) => [b.dataset.teamPermissionAction, b.checked])).toEqual([['create', true], ['give', true], ['take_back_stale', false], ['move_on_quota', false]]);
    expect(q('[data-team-dialog="permission"]')?.textContent).toContain('Never without a checkpoint.');
    click(q('[data-team-permission-action="move_on_quota"]'));
    click(q('[data-team-permission-action="take_back_stale"]'));
    click(q('[data-team-permission-confirm]'));
    expect(chosen).toEqual([{ actions: ['create', 'give', 'move_on_quota', 'take_back_stale'], hours: 4, includeSkipPermissions: false }]);
  });

  it('renews move_on_quota where it is offered, and drops it where the writer no longer acts on it', () => {
    const renewed = show({ moveOnQuota: true, initial: { actions: ['give', 'move_on_quota'], includeSkipPermissions: false } });
    expect(q<HTMLInputElement>('[data-team-permission-action="move_on_quota"]')?.checked).toBe(true);
    click(q('[data-team-permission-confirm]'));
    expect(renewed.chosen).toEqual([{ actions: ['give', 'move_on_quota'], hours: 4, includeSkipPermissions: false }]);
    act(() => root.unmount());
    root = createRoot(host);
    const dropped = show({ initial: { actions: ['give', 'move_on_quota'], includeSkipPermissions: false } });
    expect(q('[data-team-permission-action="move_on_quota"]')).toBeNull();
    click(q('[data-team-permission-confirm]'));
    expect(dropped.chosen).toEqual([{ actions: ['give'], hours: 4, includeSkipPermissions: false }]);
  });

  it('shows the machine\'s refusal and holds while sending', () => {
    show({ busy: true, error: 'team-refused-changed' });
    expect(q('[role="alert"]')?.textContent).toBe('Someone changed the team first. Look at it again, then choose again.');
    expect(q<HTMLButtonElement>('[data-team-permission-confirm]')?.disabled).toBe(true);
  });
});
