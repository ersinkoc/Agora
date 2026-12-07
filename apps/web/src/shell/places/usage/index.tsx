// Usage (t-3703): until its own place lands (agent-199's slice), today's usage panel in the main area, so the icon opens something real.
import type { Place } from '../../place';

export const usagePlace: Place = {
  id: 'usage',
  icon: 'gauge',
  labelKey: 'ide-tab-usage',
  Main: ({ host }) => <>{host.panel('usage')}</>,
};
