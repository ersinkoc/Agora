// t-2346: an agent's number after its name, its machine too where two shown agents share one, and the search by number.
import { describe, expect, it } from 'vitest';
import { agentNumber, agentNumberLabels, matchesAgentNumber, numberAlone } from './agentNumber';

describe('an agent\'s number', () => {
  it('is the number of an `agent-<n>` id on its machine, and nothing else is one', () => {
    expect(agentNumber('blackview/agent-113')).toBe('113');
    expect(agentNumber('agent-7')).toBe('7');
    for (const id of ['laptop/a1', 'mac/agent-', 'mac/agent-12x', 'mac/agent-1234567890', 'mac/shell-3', 'demo/chat', '']) expect(agentNumber(id)).toBeUndefined();
  });

  it('says the machine only where another shown agent has the same number on another machine', () => {
    const labels = agentNumberLabels([
      { id: 'blackview/agent-40', machine: 'blackview', machineId: 'blackview' },
      { id: 'mac/agent-40', machine: 'Mac‮', machineId: 'mac' },
      { id: 'blackview/agent-113', machine: 'blackview', machineId: 'blackview' },
      { id: 'laptop/a1', machine: 'Laptop', machineId: 'laptop' },
    ]);
    expect([...labels]).toEqual([
      ['blackview/agent-40', { text: 'blackview #40', full: 'blackview/agent-40' }],
      ['mac/agent-40', { text: 'Mac\\u{202e} #40', full: 'mac/agent-40' }],
      ['blackview/agent-113', { text: '#113', full: 'blackview/agent-113' }],
    ]);
    // One agent listed twice (its card in Needs you and in its group) is no clash.
    expect(agentNumberLabels([{ id: 'mac/agent-40', machine: 'mac' }, { id: 'mac/agent-40', machine: 'mac' }]).get('mac/agent-40')?.text).toBe('#40');
  });

  it('drops its machine under a head that names it, a machine with " #" in its name too (t-15613)', () => {
    expect(numberAlone({ text: 'Berlin #2 farm #40', full: 'berlin/agent-40' })).toEqual({ text: '#40', full: 'berlin/agent-40' });
    expect(numberAlone({ text: '#40', full: 'mac/agent-40' })).toEqual({ text: '#40', full: 'mac/agent-40' });
    expect(numberAlone(undefined)).toBeUndefined();
  });

  it('is found by "#123", "123" and "agent-123", and not by a part of it', () => {
    for (const q of ['#123', '123', 'agent-123']) expect(matchesAgentNumber('mac/agent-123', q)).toBe(true);
    for (const q of ['12', '#1234', 'agent-12', '', '#', 'mac']) expect(matchesAgentNumber('mac/agent-123', q)).toBe(false);
    expect(matchesAgentNumber('laptop/a1', '1')).toBe(false);
  });
});
