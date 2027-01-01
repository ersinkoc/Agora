// @vitest-environment jsdom
// t-11010: the templates Set up a flow offers. The node's tests read the same files (crates/agora-node/tests/flow_templates.rs).
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, describe, expect, it } from 'vitest';
import { languageReady, setLanguage } from '../i18n';
import { FlowTemplates } from './FlowTemplates';
import { readFlow } from './flowRead';
import { FLOW_TEMPLATES, LEAD_DEV_REVIEW_TOML, templateOf, templateDrafts, templateWords, type FlowTemplate } from './flowTemplate';

const enc = new TextEncoder();
let host: HTMLDivElement | undefined;
afterEach(() => { setLanguage('en'); host?.remove(); host = undefined; });

describe('the flow templates (t-11010)', () => {
  it('are each read by the window as the flow its file names', () => {
    expect(FLOW_TEMPLATES.length).toBeGreaterThanOrEqual(5);
    expect(FLOW_TEMPLATES.length).toBeLessThanOrEqual(7);
    for (const template of FLOW_TEMPLATES) {
      const r = readFlow(enc.encode(template.text));
      expect(r.ok ? r.flow.name : r.error, template.name).toBe(template.name);
      expect(templateOf(template.text)).toBe(template);
    }
    expect(FLOW_TEMPLATES[0]!.text).toBe(LEAD_DEV_REVIEW_TOML);
    expect(new Set(FLOW_TEMPLATES.map((x) => x.name)).size).toBe(FLOW_TEMPLATES.length);
  });

  it('has one translation per note or message in each source file', () => {
    const words = templateWords();
    for (const { name, text } of FLOW_TEMPLATES) {
      expect(words[name], name).toHaveLength((text.match(/\b(?:note|text)\s*=/g) ?? []).length);
    }
  });

  it('changes only note and message values for all six drafts and keeps each readable', async () => {
    setLanguage('en');
    expect(templateDrafts()).toEqual(FLOW_TEMPLATES);
    setLanguage('tr');
    await languageReady();
    const parts = (text: string) => text.split(/\b(?:note|text) = "([^"]*)"/g);
    for (const draft of templateDrafts()) {
      const file = FLOW_TEMPLATES.find((tpl) => tpl.name === draft.name)!;
      const before = parts(file.text);
      const after = parts(draft.text);
      expect(after.length).toBeGreaterThan(1);
      expect(after.length).toBe(before.length);
      after.forEach((value, i) => {
        if (i % 2) expect(value).not.toBe(before[i]);
        else expect(value).toBe(before[i]);
      });
      expect(readFlow(enc.encode(draft.text)).ok, draft.name).toBe(true);
    }
  });

  it('have a name and a line in every language', () => {
    for (const lang of ['en', 'tr']) {
      const ftl = readFileSync(join(__dirname, `../../../../locales/${lang}/flow-setup.ftl`), 'utf8');
      for (const { name } of FLOW_TEMPLATES) {
        expect(ftl, `${lang} ${name}`).toMatch(new RegExp(`^flow-template-${name} = \\S`, 'm'));
        expect(ftl, `${lang} ${name}`).toMatch(new RegExp(`^flow-template-${name}-about = \\S`, 'm'));
      }
    }
  });

  it('are one radio group: the arrow keys move and choose, Home and End go to the ends', () => {
    host = document.createElement('div');
    document.body.append(host);
    const root = createRoot(host);
    let chosen = 'lead-dev-review';
    const render = () => act(() => root.render(<FlowTemplates chosen={chosen} onChoose={(t: FlowTemplate) => { chosen = t.name; render(); }} />));
    render();
    const group = host.querySelector<HTMLElement>('[role="radiogroup"]')!;
    const key = (k: string) => act(() => { group.dispatchEvent(new KeyboardEvent('keydown', { key: k, bubbles: true })); });
    const tabbable = () => [...host!.querySelectorAll<HTMLButtonElement>('[role="radio"]')].filter((b) => b.tabIndex === 0).map((b) => b.dataset.flowTemplate);
    expect(tabbable()).toEqual(['lead-dev-review']);
    key('ArrowRight');
    expect(chosen).toBe('dev-review');
    expect(document.activeElement?.getAttribute('data-flow-template')).toBe('dev-review');
    key('End');
    expect(chosen).toBe(FLOW_TEMPLATES.at(-1)!.name);
    key('ArrowRight');
    expect(chosen).toBe('lead-dev-review');
    key('ArrowUp');
    expect(chosen).toBe(FLOW_TEMPLATES.at(-1)!.name);
    key('Home');
    expect(chosen).toBe('lead-dev-review');
    expect(tabbable()).toEqual(['lead-dev-review']);
    act(() => root.unmount());
  });
});
