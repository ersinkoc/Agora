import { useState } from 'react';
import type { Place, PlaceProps } from './place';

// Office: the map's 3D Office in the main area (the map's own switch still offers the flat map).
const MAP_VIEW_KEY = 'agora.map.view';
function OfficeMain({ host }: PlaceProps) {
  useState(() => { try { localStorage.setItem(MAP_VIEW_KEY, 'office'); } catch { /* the map's own default */ } return 0; });
  return <>{host.panel('map')}</>;
}

export const officePlace: Place = { id: 'office', icon: 'office', labelKey: 'shell-place-office', Main: OfficeMain };
