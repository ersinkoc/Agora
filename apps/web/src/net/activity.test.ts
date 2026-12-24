import { describe, expect, it } from 'vitest';
import { agora } from '../gen/agora.js';
import { activityOf, activityWords, applyActivity, MAX_ACTIVITY, saysWhat, shortPath, shownActivity, type ActivityV } from './activity';
import { activityText } from './activityText';

const v1 = agora.v1;
const line = (over: Partial<agora.v1.AgentActivity.$Properties> = {}): agora.v1.AgentActivity.$Properties =>
  ({ agentId: 'n/a', nodeId: 'n', toolKind: v1.ToolKind.TOOL_KIND_EDIT, path: 'src/auth.rs', sinceMs: 5, ...over });

describe('ADR-0161 activity lines', () => {
  it('reads a line, and a clear as none', () => {
    expect(activityOf(line(), 100)).toEqual({ kind: 'edit', path: 'src/auth.rs', tool: '', step: '', cut: false, sinceMs: 5 });
    expect(activityOf({ agentId: 'n/a', nodeId: 'n' }, 100)).toBeUndefined();
    // A kind a newer node adds reads as none; the time is never later than this window's clock.
    expect(activityOf(line({ toolKind: 99 as agora.v1.ToolKind, path: '', step: 'Plan it', sinceMs: 500 }), 100)).toEqual({ path: '', tool: '', step: 'Plan it', cut: false, sinceMs: 100 });
  });

  it('reads a plan\'s counts, clamped, and keeps a count alone as a line without words', () => {
    expect(activityOf(line(), 100)).not.toHaveProperty('plan');
    expect(activityOf(line({ planDone: 2, planTotal: 5 }), 100)?.plan).toEqual({ done: 2, total: 5 });
    expect(activityOf(line({ planDone: 7, planTotal: 5 }), 100)?.plan).toEqual({ done: 5, total: 5 });
    expect(activityOf(line({ planDone: 4000, planTotal: 5000 }), 100)?.plan).toEqual({ done: 999, total: 999 });
    const alone = activityOf({ agentId: 'n/a', nodeId: 'n', planDone: 0, planTotal: 3 }, 100);
    expect(alone?.plan).toEqual({ done: 0, total: 3 });
    expect(alone && saysWhat(alone)).toBe(false);
    expect(saysWhat(activityOf(line(), 100)!)).toBe(true);
    // Steps done of no plan are no plan: beside a call nothing is said, alone it is the clear.
    expect(activityOf(line({ planDone: 3 }), 100)).not.toHaveProperty('plan');
    expect(activityOf({ agentId: 'n/a', nodeId: 'n', planDone: 3 }, 100)).toBeUndefined();
  });

  it('takes a changed count as a changed line', () => {
    const lines = new Map<string, ActivityV>();
    expect(applyActivity(lines, line({ planDone: 1, planTotal: 5 }), 10)).toBe(true);
    expect(applyActivity(lines, line({ planDone: 1, planTotal: 5 }), 10)).toBe(false);
    expect(applyActivity(lines, line({ planDone: 2, planTotal: 5 }), 10)).toBe(true);
    expect(applyActivity(lines, line({ planDone: 2, planTotal: 6 }), 10)).toBe(true);
    expect(applyActivity(lines, line(), 10)).toBe(true);
    expect(lines.get('n/a')?.plan).toBeUndefined();
  });

  it('shows hidden characters in the agent\'s words, never as they are', () => {
    expect(activityOf(line({ path: 'a‮b.rs' }), 100)?.path).not.toContain('‮');
  });

  it('sets, replaces and clears a line, and says when nothing changed', () => {
    const lines = new Map<string, ActivityV>();
    expect(applyActivity(lines, line(), 10)).toBe(true);
    expect(applyActivity(lines, line(), 10)).toBe(false);
    expect(applyActivity(lines, line({ path: 'src/lib.rs' }), 10)).toBe(true);
    expect(lines.get('n/a')?.path).toBe('src/lib.rs');
    expect(applyActivity(lines, { agentId: 'n/a', nodeId: 'n' }, 10)).toBe(true);
    expect(lines.size).toBe(0);
    expect(applyActivity(lines, { agentId: 'n/a', nodeId: 'n' }, 10), 'a clear of nothing').toBe(false);
    expect(applyActivity(lines, line({ agentId: '' }), 10)).toBe(false);
    expect(applyActivity(lines, line({ agentId: 'x'.repeat(301) }), 10)).toBe(false);
  });

  it('keeps at most MAX_ACTIVITY lines', () => {
    const lines = new Map<string, ActivityV>();
    for (let i = 0; i < MAX_ACTIVITY; i++) applyActivity(lines, line({ agentId: `n/${i}` }), 0);
    expect(applyActivity(lines, line({ agentId: 'n/more' }), 0)).toBe(false);
    expect(applyActivity(lines, line({ agentId: 'n/0', path: 'other' }), 0), 'a known agent still changes').toBe(true);
  });

  it('is shown only for a running agent at work', () => {
    const lines = new Map<string, ActivityV>();
    applyActivity(lines, line(), 0);
    expect(shownActivity(lines, 'n/a', true, 'working')?.path).toBe('src/auth.rs');
    expect(shownActivity(lines, 'n/a', true, 'needs-you')).toBeUndefined();
    expect(shownActivity(lines, 'n/a', true, 'idle')).toBeUndefined();
    expect(shownActivity(lines, 'n/a', false, 'working')).toBeUndefined();
  });

  it('keeps a path\'s end, the file name', () => {
    expect(shortPath('src/auth.rs', false, 40)).toBe('src/auth.rs');
    expect(shortPath('src/auth.rs', true, 40)).toBe('…src/auth.rs');
    expect(shortPath('crates/agora-hub/src/server/client.rs', false, 20)).toBe('…server/client.rs');
  });

  it('bounds a cut path to at most max characters at the exact limit', () => {
    // The ellipsis is part of the budget: a path exactly max long must still fit after the node cut it.
    expect(shortPath('1234567890ab', true, 12)).toBe('…234567890ab');
    expect(shortPath('1234567890ab', true, 12).length).toBeLessThanOrEqual(12);
    expect(activityWords({ kind: 'edit', path: '1234567890ab', tool: '', step: '', cut: true, sinceMs: 0 }, 12).args.path).toBe('…234567890ab');
    // The neighbouring branches keep their behaviour.
    expect(shortPath('1234567890ab', false, 12)).toBe('1234567890ab');
    expect(shortPath('1234567890a', true, 12)).toBe('…1234567890a');
  });

  it('never splits a surrogate pair when cutting a path or step', () => {
    const path = 'src/ab/🙂' + 'a'.repeat(32);
    const cutPath = shortPath(path, false, 34);
    expect(cutPath).toBe('…🙂' + 'a'.repeat(32));
    expect([...cutPath].length).toBeLessThanOrEqual(34);
    const step = 'a'.repeat(32) + '🙂more';
    const cutStep = activityWords({ path: '', tool: '', step, cut: false, sinceMs: 0 }, 34).args.step ?? '';
    expect(cutStep).toBe('a'.repeat(32) + '🙂…');
    expect([...cutStep].length).toBeLessThanOrEqual(34);
  });

  it('words a call, a tool and a step', () => {
    expect(activityWords({ kind: 'edit', path: 'src/auth.rs', tool: '', step: '', cut: false, sinceMs: 0 }, 40)).toEqual({ id: 'activity-edit', args: { path: 'src/auth.rs' } });
    expect(activityWords({ kind: 'run', path: '', tool: '', step: '', cut: false, sinceMs: 0 }, 40)).toEqual({ id: 'activity-run-none', args: {} });
    expect(activityWords({ path: '', tool: 'grep', step: '', cut: false, sinceMs: 0 }, 40)).toEqual({ id: 'activity-tool', args: { tool: 'grep' } });
    expect(activityWords({ path: '', tool: '', step: 'Write the tests', cut: true, sinceMs: 0 }, 40)).toEqual({ id: 'activity-step', args: { step: 'Write the tests…' } });
    expect(activityText({ kind: 'edit', path: 'src/auth.rs', tool: '', step: '', cut: false, sinceMs: 0 })).toContain('src/auth.rs');
  });
});
