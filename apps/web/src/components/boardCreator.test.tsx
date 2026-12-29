// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it } from 'vitest';
import { setLanguage, t } from '../i18n';
import type { BoardModel } from '../net/view';
import { createdByText } from './BoardCard';
import { BoardColumns } from './BoardBody';

// t-6462: on a machine's own board the hub has only that machine's word for who created a card (`TaskFields.created_by`), so the card
// says it as the machine's claim, and a card its flow made as the flow's, no person; the shared board's creator is said as before.
(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLDivElement;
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
});

const tasks: BoardModel['tasks'] = [
  { id: 'p/1', taskId: 't-1', title: 'Port the parser', status: 'open', owner: '', fields: { createdBy: 'Ada' } },
  { id: 'p/2', taskId: 't-2', title: 'Review: Port the lexer', status: 'open', owner: '', fields: { createdBy: 'flow' } },
  { id: 'p/3', taskId: 't-3', title: 'No creator', status: 'open', owner: '' },
];
const said = () => [...host.querySelectorAll('[data-created-by]')].map((e) => e.textContent);

it("says a machine board's creator as that machine's word, and its flow as the flow", () => {
  act(() => root.render(<BoardColumns board={{ projectId: 'p', project: 'shop', writer: { id: 'n1', name: 'laptop' }, folders: [], leases: [], tasks }} />));
  expect(said()).toEqual(['Created by Ada, as laptop says', 'Created by the flow, as laptop says']);
});

it("names the shared board's flow without rewriting people's names", () => {
  act(() => root.render(<BoardColumns board={{ projectId: 'p', project: 'shop', shared: true, folders: [], leases: [], tasks }} />));
  expect(said()).toEqual(['Created by Ada', 'Created by the flow']);
});

it('words both in Turkish, and never lets a name or machine carry controls', () => {
  setLanguage('tr');
  expect(createdByText('flow')).toBe('Oluşturan akış');
  expect(createdByText('owner')).toBe('Oluşturan sahip');
  expect(createdByText('owner', 'desk')).toBe('Oluşturan sahip, desk makinesinin söylediğine göre');
  expect(createdByText('Flower')).toBe('Oluşturan Flower');
  expect(t('flow-run-your-review')).toBe('İncelemenizi bekliyor');
  expect(t('flow-pause-stopped')).toContain('Akış durduruldu.');
  expect(createdByText('Ada', 'laptop')).toBe('Oluşturan Ada, laptop makinesinin söylediğine göre');
  expect(createdByText('flow', 'laptop')).toBe('Oluşturan akış, laptop makinesinin söylediğine göre');
  setLanguage('en');
  expect(createdByText('A‮da', 'lap\u0007top')).not.toMatch(/[‮\u0007]/);
});
