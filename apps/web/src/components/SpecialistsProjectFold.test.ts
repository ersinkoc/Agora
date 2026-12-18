import { describe, expect, it } from 'vitest';
import { assignmentLabels } from './Specialists';
import { runBytes, WIRE_ROLE, type TeamV } from '../net/team';

const RUN1 = '01'.repeat(16);
const RUN2 = '02'.repeat(16);

describe('Specialists assignmentLabels folds projectId', () => {
  it('retains assignment labels when specialistCatalogue projectId differs by remote case (F517099)', async () => {
    const team = {
      projectId: 'github.com/Acme/Repo#root',
      writer: 'n1',
      version: '3',
      members: [
        {
          identity: { node: 'n1', agent: 'a1', firstRun: RUN1 },
          role: 'developer',
          boundRun: RUN2,
        },
      ],
    } as unknown as TeamV;
    const reply = {
      specialistCatalogue: {
        projectId: 'github.com/acme/repo#root',
        teamVersion: '3',
        definitions: [
          {
            role: { id: '1', revision: '1' },
            base: WIRE_ROLE.developer,
            name: 'Architect',
            icon: 'stack',
            instructions: 'Design well',
          },
        ],
        assignments: [
          {
            role: { id: '1', revision: '1' },
            agent: { nodeId: 'n1', agentId: 'a1', firstRunId: runBytes(RUN1) },
            runId: runBytes(RUN2),
          },
        ],
      },
    };
    const res = await assignmentLabels(async () => reply as never, team);
    expect(res.size).toBe(1);
    expect([...res.values()][0]?.name).toBe('Architect');
  });
});
