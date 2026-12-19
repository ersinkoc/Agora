// t-11050 (ADR-0024 Amendment C, S1): every old and new address of a place lands in that place.
import { describe, expect, it } from 'vitest';
import { NEW_ADDRESS, placeOfAddress } from './placeAddress';

describe('placeOfAddress', () => {
  it('names the place of each old address', () => {
    expect(placeOfAddress('#/needs')).toEqual({ place: 'needs' });
    expect(placeOfAddress('#/board')).toEqual({ place: 'board' });
    expect(placeOfAddress('#/changes')).toEqual({ place: 'changes' });
    expect(placeOfAddress('#/usage')).toEqual({ place: 'usage' });
    expect(placeOfAddress('#/office')).toEqual({ place: 'office' });
    expect(placeOfAddress('#/messages')).toEqual({ place: 'chat' });
  });
  it('keeps the item an old address names', () => {
    expect(placeOfAddress('#/approvals/node-1%2Fapp-9')).toEqual({ place: 'needs', item: 'node-1/app-9' });
    expect(placeOfAddress('#/messages/to-me')).toEqual({ place: 'chat', item: 'to-me' });
    expect(placeOfAddress('#/messages/chan%3Aproject/m-1')).toEqual({ place: 'chat', item: 'chan:project' });
    expect(placeOfAddress('#/approvals/')).toEqual({ place: 'needs' });
    expect(placeOfAddress('#/approvals/%E0%A4%A')).toEqual({ place: 'needs' });
  });
  it('names the place of each new address, with its item and section', () => {
    expect(placeOfAddress('#/home')).toEqual({ place: 'home' });
    expect(placeOfAddress('#/home/needs/node-1%2Fapp-9')).toEqual({ place: 'needs', item: 'node-1/app-9' });
    expect(placeOfAddress('#/home/needs')).toEqual({ place: 'needs' });
    expect(placeOfAddress('#/agents')).toEqual({ place: 'agents' });
    expect(placeOfAddress('#/agents/mac%2Fa1')).toEqual({ place: 'agents', item: 'mac/a1' });
    expect(placeOfAddress('#/projects')).toEqual({ place: 'board' });
    expect(placeOfAddress('#/projects/p1')).toEqual({ place: 'board', item: 'p1' });
    expect(placeOfAddress('#/projects/p1/tasks')).toEqual({ place: 'board', item: 'p1', section: 'tasks' });
    expect(placeOfAddress('#/chat')).toEqual({ place: 'chat' });
    expect(placeOfAddress('#/chat/to-me')).toEqual({ place: 'chat', item: 'to-me' });
    // t-11057: the old filter folders keep their address; Team chat opens All messages with that chip on (or Show activity, for activity).
    for (const filter of ['from-me', 'needs-reply', 'activity']) expect(placeOfAddress(`#/chat/${filter}`)).toEqual({ place: 'chat', item: filter });
  });
  it('leaves what is not a place’s address to the rest of the window', () => {
    for (const h of ['', '#', '#/', '#/demo', '#/agent/a1', '#/machines', '#/machines/laptop', '#/settings', '#/device', '#/device/flows', '#/audit', '#/gallery', '#/boards', '#/needsyou', '#/homes']) {
      expect(placeOfAddress(h), h).toBeUndefined();
    }
  });
  it('gives every old address its new one', () => {
    expect(NEW_ADDRESS['#/needs']).toBe('#/home');
    expect(NEW_ADDRESS['#/board']).toBe('#/projects');
    expect(NEW_ADDRESS['#/messages']).toBe('#/chat');
    expect(NEW_ADDRESS['#/agent']).toBe('#/agents');
    expect(NEW_ADDRESS['#/device']).toBe('#/settings');
  });
});
