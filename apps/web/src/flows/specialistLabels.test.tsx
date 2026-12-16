// @vitest-environment jsdom
import { renderToStaticMarkup } from "react-dom/server";
import { setLanguage } from "../i18n";
import { expect, it } from 'vitest';
import { assignmentLabels, SpecialistPicker } from '../components/Specialists';
import { WIRE_ROLE, type TeamV } from '../net/team';

it('shows a specialty beside only the exact named agent, run and team version', async () => {
  const identity = { node: 'n', agent: 'a', firstRun: '01'.repeat(16) };
  const team: TeamV = { projectId: 'p', writer: 'n', version: '4', members: [
    { identity, role: 'developer', boundRun: '02'.repeat(16) },
  ] };
  const role = { id: 2, revision: 3 };
  const catalogue = { projectId: 'p', teamVersion: 4, definitions: [
    { name: 'Design', icon: 'palette', instructions: 'Check spacing.', role, base: WIRE_ROLE.developer },
  ], assignments: [
    { agent: { nodeId: 'n', agentId: 'a', firstRunId: new Uint8Array(16).fill(1) }, runId: new Uint8Array(16).fill(2), role },
  ] };
  const send = async () => ({ specialistCatalogue: catalogue });
  expect((await assignmentLabels(send, team)).get(JSON.stringify(['n', 'a', identity.firstRun]))).toEqual({
    name: 'Design', base: 'developer', icon: 'palette', instructions: 'Check spacing.', id: '2', revision: '3', run: '02'.repeat(16),
  });
  expect((await assignmentLabels(send, { ...team, version: '5' })).size).toBe(0);
  catalogue.assignments[0]!.runId.fill(3);
  expect((await assignmentLabels(send, team)).size).toBe(0);
  catalogue.assignments[0]!.runId.fill(2);
  catalogue.definitions[0]!.role = { ...role, revision: 4 };
  expect((await assignmentLabels(send, team)).size).toBe(0);
});

it('offers running specialists by base role and shows the selected identity’s brief', () => {
  setLanguage('en');
  const agent = { node: 'n', agent: 'a', name: 'Dev', machine: 'Studio', firstRun: '01'.repeat(16), running: true };
  const names = new Map([[JSON.stringify(['n', 'a', agent.firstRun]), {
    id: '2', revision: '3', run: '02'.repeat(16), name: 'Design', base: 'developer' as const, icon: 'palette' as const, instructions: 'Check spacing.',
  }]]);
  const picker = (slot: string, selected = agent, running = true) => renderToStaticMarkup(
    <SpecialistPicker names={names} agents={[{ ...agent, running }]} slot={slot} selected={selected} disabled={false} choose={() => {}} />);
  expect(picker('developer')).toContain('Check spacing.');
  expect(picker('custom')).toContain('aria-pressed="true"');
  expect(picker('reviewer')).toBe('');
  expect(picker('developer', agent, false)).toBe('');
  expect(picker('developer', { ...agent, firstRun: '03'.repeat(16) })).not.toContain('Check spacing.');
});
