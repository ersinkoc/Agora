import { describe, expect, it } from 'vitest';
import { renderToStaticMarkup } from 'react-dom/server';
import { TEAM_ROLES } from '../../net/team';
import { RoleBadge } from './RoleBadge';

describe('t-5806 RoleBadge', () => {
  it('shows nothing without a role', () => {
    expect(renderToStaticMarkup(<RoleBadge />)).toBe('');
  });

  it('fills the leader and outlines the other roles, each with its word and a one-letter form', () => {
    for (const role of TEAM_ROLES) {
      const html = renderToStaticMarkup(<RoleBadge role={role} />);
      expect(html).toContain(`data-team-role-badge="${role}"`);
      expect(html).toContain(role === 'leader' ? 'role-badge--leader' : 'role-badge--quiet');
      // The word for wide screens and screen readers, one letter (hidden from them) for a narrow one.
      expect(html).toMatch(/<span class="max-md:sr-only">[^<]+<\/span><span aria-hidden="true" class="hidden max-md:inline">[^<]{1,2}<\/span>/);
    }
    expect(renderToStaticMarkup(<RoleBadge role="leader" />)).toContain('>Leader<');
  });

  it('dims a role whose agent is not at work there now and says why, as a tooltip and to screen readers', () => {
    const html = renderToStaticMarkup(<RoleBadge role="leader" away="not-running" />);
    expect(html).toContain('role-badge--away');
    expect(html).toContain('title="Leader not running"');
    expect(html).toContain('<span class="sr-only">, Leader not running</span>');
    expect(renderToStaticMarkup(<RoleBadge role="developer" away="offline" />)).toContain('title="Developer: Offline"');
  });

  it('keeps the word only for screen readers when compact', () => {
    const html = renderToStaticMarkup(<RoleBadge role="reviewer" compact />);
    expect(html).toContain('<span class="sr-only">Reviewer</span><span aria-hidden="true">R</span>');
  });
});
