import { describe, expect, it } from 'vitest';
import { renderToStaticMarkup } from 'react-dom/server';
import { TEAM_ROLES } from '../../net/team';
import { RoleBadge } from './RoleBadge';

describe('t-5806 RoleBadge', () => {
  it('shows nothing without a role', () => {
    expect(renderToStaticMarkup(<RoleBadge />)).toBe('');
  });

  it('outlines every role, the leader\'s with its accent crown, each with its word and an icon; only the leader keeps its word on a narrow screen (t-11062)', () => {
    for (const role of TEAM_ROLES) {
      const html = renderToStaticMarkup(<RoleBadge role={role} />);
      expect(html).toContain(`data-team-role-badge="${role}"`);
      expect(html).toContain(role === 'leader' ? 'role-badge--leader' : 'role-badge--quiet');
      expect(html).toContain('<svg');
      expect(html.includes('max-md:sr-only')).toBe(role !== 'leader');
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
    expect(html).toContain('<span class="sr-only">Reviewer</span>');
  });
});
