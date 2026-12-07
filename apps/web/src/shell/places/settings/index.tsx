// Settings (t-3703): until its own place lands (agent-199's slice), the icon opens today's Settings page.
import type { Place } from '../../place';

export const settingsPlace: Place = {
  id: 'settings',
  icon: 'settings',
  labelKey: 'settings-link',
  foot: true,
  href: '#/device',
  Main: () => null,
};
