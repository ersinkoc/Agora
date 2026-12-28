import { expect, it } from 'vitest';
import { addressOfPlace } from '../net/placeAddress';
import { opensBoard } from './opensBoard';

it('knows the addresses that open a project (t-15604)', () => {
  for (const hash of [addressOfPlace('board', 'x', 'columns'), addressOfPlace('board', 'x'), '#/projects', '#/board', '#/board/github.com%2Facme%2Fshop', '#/board/x/tasks', '#/board/flow']) expect(opensBoard(hash), hash).toBe(true);
  for (const hash of ['', '#/', '#/projectsx', '#/agents/agent-1', '#/boards', '#/gallery/board', '#/chat/board']) expect(opensBoard(hash), hash).toBe(false);
});
