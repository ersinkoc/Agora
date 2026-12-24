// @vitest-environment jsdom
import { act, createElement } from 'react';
import { createRoot } from 'react-dom/client';
import { HEAD_VIEW_KEY, useHeadView } from '../layout/headView';
import { FOLDED_GROUPS_KEY, useFoldedGroups } from './foldedGroups';
import { beforeEach, expect, it, vi } from 'vitest';
import { agentNameOf, resetAgentNames, setAgentName, subscribeAgentNames } from './agentNames';
import { agentNamesSync, initAgentNamesSync, TAG_KEY } from './agentNamesSync';
import { accountsSnapshot, accountsValue, allowMerging, resetAccounts, setAccountWord, withWord } from './accountWords';
import { addProject, pinProject, projectListSnapshot, resetProjectList, STORAGE_KEY } from './projectList';
import { chooseMachineColour, MACHINE_COLOURS_KEY, machineColourChoices, setMachineColourChoices, subscribeMachineColours } from './machineColour';
import { chooseProjectColour, PROJECT_COLOURS_KEY, projectColourChoices, setProjectColourChoices } from './projectColour';
import { initFrameColoursSync } from './frameColoursSync';
import { frameColourTimes, stampFrameColour } from './frameColourAt';

initAgentNamesSync();
initFrameColoursSync();
const names = 'agora.agentNames.v1';
const otherName = () => localStorage.setItem(names, JSON.stringify({ v: 1, names: { b: { name: 'Other', at: 20 } } }));
beforeEach(() => {
  localStorage.clear();
  resetAgentNames();
  resetAccounts();
  resetProjectList();
});

it('keeps a second rename even before the storage event', () => {
  setAgentName('a', 'First', localStorage, 10);
  otherName();
  setAgentName('c', 'Third', localStorage, 30);
  expect(agentNameOf('b')).toBe('Other');
  expect(Object.keys(JSON.parse(localStorage.getItem(names)!).names).sort()).toEqual(['a', 'b', 'c']);
});

it('updates an idle window without writing back on the storage event', () => {
  expect(agentNameOf('b')).toBeUndefined();
  const onChange = vi.fn();
  const off = subscribeAgentNames(onChange);
  try {
    otherName();
    window.dispatchEvent(new StorageEvent('storage', { key: names, newValue: 'stale' }));
    expect(onChange).toHaveBeenCalledOnce();
    expect(agentNameOf('b')).toBe('Other');
  } finally { off(); }
});

it('takes back an account decision that arrived in the other window', () => {
  accountsSnapshot();
  const other = withWord(new Map(), 'codex', ['desk', 'lab'], 'apart', 12);
  localStorage.setItem('agora.accounts.v1', JSON.stringify(accountsValue(other, { future: 1 })));
  allowMerging('codex', 'desk', localStorage, 30);
  expect(JSON.parse(localStorage.getItem('agora.accounts.v1')!)).toMatchObject({ future: 1 });
  expect([...accountsSnapshot().values()]).toEqual([{ tool: 'codex', machines: ['desk', 'lab'], state: 'none', at: 30 }]);
});

it('leaves a newer account format untouched', () => {
  accountsSnapshot();
  const other = '{"agora-accounts":2}';
  localStorage.setItem('agora.accounts.v1', other);
  setAccountWord('codex', ['desk', 'lab'], 'apart');
  expect(localStorage.getItem('agora.accounts.v1')).toBe(other);
});

it('pins the other window’s project with its folder and extra fields intact', () => {
  projectListSnapshot();
  const folders = [{ node: 'desk', path: '/new' }];
  localStorage.setItem(STORAGE_KEY, JSON.stringify({ 'agora-projects': 1, future: 1, projects: { repo: { name: 'New', at: 20, folders, flag: true } } }));
  expect(projectListSnapshot().get('repo')?.folders).toEqual(folders); // Undo reads before the edit.
  pinProject('repo', true, '', localStorage, 30);
  expect(JSON.parse(localStorage.getItem(STORAGE_KEY)!)).toMatchObject({ future: 1, projects: { repo: { name: 'New', folders, pinned: true, flag: true } } });
});

it('leaves a newer project format alone even when it arrived after load', () => {
  projectListSnapshot();
  const other = '{"agora-projects":2}';
  localStorage.setItem(STORAGE_KEY, other);
  addProject('repo', 'New', { node: 'desk', path: '/new' });
  expect(localStorage.getItem(STORAGE_KEY)).toBe(other);
});

it('keeps other frame choices paired with their timestamps even before a storage event', () => {
  setMachineColourChoices({});
  setProjectColourChoices({});
  stampFrameColour('machines', 'desk', 8);
  stampFrameColour('projects', 'repo', 9);
  localStorage.setItem(MACHINE_COLOURS_KEY, JSON.stringify({ v: 1, machines: { desk: 'teal' } }));
  localStorage.setItem(PROJECT_COLOURS_KEY, JSON.stringify({ v: 1, projects: { repo: 'sky' } }));
  chooseMachineColour('lab', 'mint');
  chooseProjectColour('demo', 'violet');
  expect(frameColourTimes().machines.desk).toBe(8);
  expect(frameColourTimes().projects.repo).toBe(9);
  expect(machineColourChoices()).toEqual({ desk: 'teal', lab: 'mint' });
  expect(projectColourChoices()).toEqual({ repo: 'sky', demo: 'violet' });
});

it('follows another tab’s head view and folded groups without a sync engine', () => {
  const host = document.createElement('div');
  const root = createRoot(host);
  function Probe() { return [useHeadView(), ...useFoldedGroups()].join('/'); }
  try {
    act(() => root.render(createElement(Probe)));
    expect(host.textContent).toBe('agent');
    const change = (key: string, value: unknown) => {
      const newValue = JSON.stringify(value);
      localStorage.setItem(key, newValue);
      act(() => { window.dispatchEvent(new StorageEvent('storage', { key, newValue })); });
    };
    change(HEAD_VIEW_KEY, 'project');
    change(FOLDED_GROUPS_KEY, { v: 1, folded: ['laptop'] });
    expect(host.textContent).toBe('project/laptop');
  } finally { act(() => root.unmount()); }
});

it('notifies a colour subscriber and ignores a delayed event after a local choice', () => {
  setMachineColourChoices({});
  const change = vi.fn();
  const off = subscribeMachineColours(change);
  try {
    const raw = JSON.stringify({ v: 1, machines: { desk: 'sky' } });
    localStorage.setItem(MACHINE_COLOURS_KEY, raw);
    const notify = () => window.dispatchEvent(new StorageEvent('storage', { key: MACHINE_COLOURS_KEY, newValue: raw }));
    notify();
    expect(change).toHaveBeenCalledOnce();
    chooseMachineColour('desk', 'mint');
    notify();
    expect(machineColourChoices().desk).toBe('mint');
    expect(change).toHaveBeenCalledTimes(2);
  } finally { off(); }
});

it('keeps a newer clear and the edits made when storage refused writes', () => {
  const blocked = { getItem: (key: string) => localStorage.getItem(key), setItem() { throw new Error('full'); }, removeItem() {} };
  setAgentName('b', 'Old', blocked, 10);
  setAgentName('a', 'Local', blocked, 15);
  localStorage.setItem(names, JSON.stringify({ v: 1, names: { b: { name: '', at: 20 } } }));
  setAgentName('c', 'Third', localStorage, 30);
  expect(agentNameOf('b')).toBeUndefined();
  expect(agentNameOf('a')).toBe('Local');
});

it('stays on this visit when another person takes the store before the storage event', async () => {
  agentNamesSync.attach(async () => ({ userSettings: { version: 1, tag: 'first' } }));
  try {
    await agentNamesSync.settled();
    expect(localStorage.getItem(TAG_KEY)).toBe('first');
    localStorage.setItem(TAG_KEY, 'second');
    otherName();
    const theirs = localStorage.getItem(names);
    setAgentName('a', 'Mine');
    expect(agentNamesSync.status()).toBe('paused');
    expect(agentNameOf('a')).toBe('Mine');
    expect(agentNameOf('b')).toBeUndefined();
    expect(localStorage.getItem(names)).toBe(theirs);
  } finally { agentNamesSync.attach(undefined); }
});
