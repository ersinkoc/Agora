import { describe, expect, it } from 'vitest';
import { helperTree } from './model';

describe('helper family order', () => {
  it('keeps the starter before a helper even when the helper was sorted first as a leader', () => {
    const starter = { id: 'm/starter' }, helper = { id: 'm/helper', parentId: starter.id }, other = { id: 'm/other-leader' };
    expect(helperTree([helper, other, starter]).map(r => [r.agent.id, r.depth])).toEqual([
      [other.id, 0], [starter.id, 0], [helper.id, 1],
    ]);
  });

  it('keeps all generations in family order with their true depth', () => {
    const chain = Array.from({ length: 40 }, (_, i) => ({ id: `m/${i}`, ...(i ? { parentId: `m/${i - 1}` } : {}) }));
    const result = helperTree([...chain].reverse());
    expect(result.map(r => r.agent.id)).toEqual(chain.map(a => a.id));
    expect(result.map(r => r.depth)).toEqual(chain.map((_, i) => i));
    expect(new Set(result.map(r => r.agent.id)).size).toBe(chain.length);
  });

  it('shows every member once in a malformed cycle, including a helper of that cycle', () => {
    const list = [{ id: 'm/a', parentId: 'm/b' }, { id: 'm/b', parentId: 'm/a' }, { id: 'm/c', parentId: 'm/b' }, { id: 'm/self', parentId: 'm/self' }];
    const result = helperTree(list);
    expect(result).toHaveLength(list.length);
    expect(new Set(result.map(r => r.agent.id))).toEqual(new Set(list.map(a => a.id)));
  });

  it('uses the whole agent identity for a starter on another machine', () => {
    const result = helperTree([{ id: 'desk/helper', parentId: 'laptop/same' }, { id: 'desk/same' }, { id: 'laptop/same' }]);
    expect(result.map(r => [r.agent.id, r.depth])).toEqual([['desk/same', 0], ['laptop/same', 0], ['desk/helper', 1]]);
  });
});
