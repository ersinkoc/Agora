// @vitest-environment jsdom
// t-5500 (round 10, finding 6): offline, the Agents place dims its list so the rows read as last known (t-4151). The dim covered the
// list's head too, and the grouping tabs (Project, Agent, State) fell to 2.45:1 in light and 3.03:1 in dark. The head's filter, project
// and tabs still work on the last-known list, so they keep full strength; only the rows are dimmed. jsdom has no cascade for opacity, so
// the offline rule's own selectors are matched against a list shaped as the Explorer draws it in the shell.
import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';

const css = readFileSync('src/shell/shell.css', 'utf8');
/** The selectors of every shell.css rule that dims something offline (opacity below 1 under data-link='offline'). */
function dimSelectors(): string[] {
  const out: string[] = [];
  for (const m of css.matchAll(/([^{}]+)\{([^}]*)\}/g)) {
    const selectors = m[1]!.replace(/\/\*[\s\S]*?\*\//g, '').trim();
    const opacity = /opacity:\s*([\d.]+)/.exec(m[2]!)?.[1];
    if (!selectors.includes("data-link='offline'") || opacity === undefined || Number(opacity) >= 1) continue;
    out.push(...selectors.split(',').map((s) => s.trim()).filter(Boolean));
  }
  return out;
}

function agentsPlace(): HTMLElement {
  const shell = document.createElement('div');
  shell.className = 'shell';
  shell.dataset.link = 'offline';
  shell.innerHTML = `<div class="shell-side"><div class="shell-fill"><aside data-region="sidebar">
      <div class="agent-list-head"><label><input type="search" data-probe="filter"></label><button class="agent-list-head__project" data-probe="project">All</button></div>
      <div role="tablist" class="agent-list-head__tabs"><button role="tab" data-probe="tab">Project</button></div>
      <nav data-agent-count="1"><section class="ide-group"><ul><li><a data-probe="row">shell · mint</a></li></ul></section></nav>
    </aside></div></div>`;
  document.body.append(shell);
  return shell;
}

const dimmed = (el: Element, selectors: string[]) => {
  for (let at: Element | null = el; at; at = at.parentElement) if (selectors.some((s) => at!.matches(s))) return true;
  return false;
};

describe('the Agents list offline', () => {
  it('dims the rows, read as last known', () => {
    const place = agentsPlace();
    expect(dimmed(place.querySelector('[data-probe="row"]')!, dimSelectors())).toBe(true);
    place.remove();
  });
  it('keeps the filter, the project and the grouping tabs at full strength', () => {
    const place = agentsPlace();
    const selectors = dimSelectors();
    for (const probe of ['filter', 'project', 'tab']) expect(dimmed(place.querySelector(`[data-probe="${probe}"]`)!, selectors), probe).toBe(false);
    place.remove();
  });
});
