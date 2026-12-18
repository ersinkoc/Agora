import { describe, expect, it } from 'vitest';
import { projectsOf } from './paletteExtras';
import type { AgentTileModel } from '../model';

describe('paletteExtras projectsOf', () => {
  it('deduplicates projects across differently-cased remote project ids', () => {
    const agents = [
      { id: 'n1/a1', projectId: 'github.com/Acme/Repo#root', project: 'repo' },
      { id: 'n2/a2', projectId: 'github.com/acme/repo#root', project: 'repo' },
      { id: 'n3/a3', projectId: 'github.com/acme/other#root', project: 'other' },
    ] as unknown as AgentTileModel[];
    expect(projectsOf(agents)).toHaveLength(2);
  });
});
