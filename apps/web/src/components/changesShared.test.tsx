import { beforeEach, describe, expect, it } from 'vitest';
import { renderToStaticMarkup } from 'react-dom/server';
import { setLanguage, t } from '../i18n';
import type { AgentTileModel } from '../model';
import { Details } from './Inspector';
import { pathParts } from '../net/paneTools';

const none = { fleet: [], attention: [], approvals: [], boards: [], messages: [], onOpen: () => {}, onResolve: () => {} };
const shared: AgentTileModel = { id: 'n/agent-2', name: 'shell · amber', accent: '#fff', machine: 'blackview', workspace: '/home/me/code/login-fix', project: 'login-fix', state: 'idle', preview: '', shared: true, filesChanged: 3, workspaceRef: { node: 'n', id: 'directory:/home/me/code/login-fix', directory: true } };

// #1017: a folder two agents share is one row of the right panel's Changes, about the folder (ADR-0052), with its count in view.
describe('a shared folder in the Changes panel', () => {
  for (const lang of ['en', 'tr'] as const) {
    describe(lang, () => {
      beforeEach(() => setLanguage(lang));
      it('names the folder and says the changes are the shared folder\'s, never one agent\'s, and names the path once', () => {
        const html = renderToStaticMarkup(<Details tab="changes" {...none} changed={[shared]} onReview={() => {}} onPane={() => {}} />);
        expect(html).toContain(t('changes-shared'));
        expect(html).toContain('blackview');
        expect(html).toContain(t('changes-files', { count: 3 }));
        expect(html).not.toContain('shell · amber');
        const text = html.replace(/<[^>]*>/g, '');
        expect(text.split('/home/me/code/login-fix').length - 1).toBe(1);
      });
      it('keeps the count with the heading and held work below the shared path', () => {
        const held = { ...shared, workspace: 'C:\\work\\proj', heldTooLong: { files: 3, commits: 1 } };
        const html = renderToStaticMarkup(<Details tab="changes" {...none} changed={[held]} onReview={() => {}} onPane={() => {}} />);
        expect(html).toContain(t('changes-files', { count: 3 }));
        expect(html).toContain('data-held-too-long');
        expect(html).toMatch(/kit-tag flex-none[^]*blackview[^]*\\proj<\/span>[^]*data-held-too-long/);
      });
      it('lets a long row shrink to the panel, so the count and the pane button stay in view', () => {
        const html = renderToStaticMarkup(<Details tab="changes" {...none} changed={[shared]} onReview={() => {}} onPane={() => {}} />);
        // A grid column is as wide as its widest row unless it may shrink: `grid-cols-1` is `minmax(0, 1fr)`.
        expect(html).toMatch(/<ul class="[^"]*\bgrid-cols-1\b/);
      });
      it('cuts a long path in the middle so the folder name stays, and gives the full path and the machine in its tooltip', () => {
        const path = '/home/someone/Code/clients/acme/services/login-fix';
        const html = renderToStaticMarkup(<Details tab="changes" {...none} changed={[{ ...shared, workspace: path }]} onReview={() => {}} onPane={() => {}} />);
        expect(html).toContain(`title="${path} · blackview"`);
        // What leads to the folder gives way (it ends in an ellipsis); the folder's name never shrinks. The text is the whole path.
        expect(html).toContain('<span dir="ltr" class="flex min-w-0 grow basis-16"><span class="min-w-0 truncate">/home/someone/Code/clients/acme/services</span><span class="max-w-full flex-none truncate">/login-fix</span>');
        // The machine leads the second line, so it is in view however narrow the panel.
        expect(html).toMatch(/<span class="flex min-w-0 flex-wrap text-xs text-muted"><span class="max-w-full flex-none truncate whitespace-pre">blackview · /);
      });
      // t-5389 (UI round 9, finding 1): the row's title is the project and its branch, never a file-system path; the path is the
      // second line's, after the machine and the words "Shared folder".
      it('titles the row by the project and its branch, and puts the path on the second line', () => {
        const html = renderToStaticMarkup(<Details tab="changes" {...none} changed={[{ ...shared, branch: 'fix/login' }]} onReview={() => {}} onPane={() => {}} />);
        expect(html).toMatch(/<b class="[^"]*">login-fix<\/b><span class="[^"]*">fix\/login<\/span>/);
        const text = html.replace(/<[^>]*>/g, '');
        expect(text).toContain(`blackview · ${t('changes-shared')} · /home/me/code/login-fix`);
      });
      it('titles a folder with no project by its own name', () => {
        const html = renderToStaticMarkup(<Details tab="changes" {...none} changed={[{ ...shared, project: undefined }]} onReview={() => {}} onPane={() => {}} />);
        expect(html).toMatch(/<b class="[^"]*">login-fix<\/b>/);
      });
      it('keeps an agent\'s own folder titled by the agent, with its branch and its path cut in the middle on the second line', () => {
        const own: AgentTileModel = { ...shared, shared: false, branch: 'agent/amber', workspace: '/home/me/.agora/worktrees/amber-1' };
        const html = renderToStaticMarkup(<Details tab="changes" {...none} changed={[own]} onReview={() => {}} onPane={() => {}} />);
        expect(html).toMatch(/<b class="[^"]*">shell · amber<\/b>/);
        const text = html.replace(/<[^>]*>/g, '');
        expect(text).toContain('blackview · agent/amber · /home/me/.agora/worktrees/amber-1');
        expect(html).toContain('<span class="min-w-0 truncate">/home/me/.agora/worktrees</span><span class="max-w-full flex-none truncate">/amber-1</span>');
      });
    });
  }
});

describe('a path in two parts', () => {
  it('splits off the folder name with its separator, on either kind of machine', () => {
    expect(pathParts('/home/me/code/login-fix')).toEqual({ dir: '/home/me/code', name: '/login-fix' });
    expect(pathParts('C:\\Users\\me\\agora')).toEqual({ dir: 'C:\\Users\\me', name: '\\agora' });
    expect(pathParts('/srv')).toEqual({ dir: '', name: '/srv' });
    expect(pathParts('proj')).toEqual({ dir: '', name: 'proj' });
  });
});
