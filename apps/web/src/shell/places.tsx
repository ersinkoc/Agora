// The shell's places, in the icon bar's order (t-3703; docs/ux/mockups/2026-12-shell). Each place has a file of its own; this is only
// their list.
import { needsCount } from '../net/homeQueue';
import { agentsPlace } from './AgentsPlace';
import { boardPlace } from './BoardPlace';
import { chatPlace } from './ChatPlace';
import { HomeMain, HomeSecond, homeItemLabel } from './HomeQueue';
import { machinesPlace } from './MachinesPlace';
import { officePlace } from './OfficePlace';
import type { Place } from './place';
import { settingsPlace } from './places/settings';
import { usagePlace } from './places/usage';

export const PLACES: readonly Place[] = [
  // t-11053 (ADR-0024 Amendment C): Home holds the queue, so it carries Needs you's count; the Needs you place is gone.
  { id: 'home', icon: 'home', labelKey: 'home-title', count: needsCount, tone: 'needs', itemLabel: homeItemLabel, Second: HomeSecond, Main: HomeMain },
  agentsPlace,
  boardPlace,
  chatPlace,
  usagePlace,
  machinesPlace,
  officePlace,
  settingsPlace,
];
