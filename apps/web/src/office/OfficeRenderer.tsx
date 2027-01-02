import { useLayoutEffect } from 'react';
import { LoadingPane } from '../shell/LoadingShape';
import { whenReleased } from './releaseContext';
import { OfficeScene } from './scene';

// Only a mounted 3D view receives the constructor. The Office keeps its selection across Plan and 3D.
// The room is kept as while the code loads, when an Office closed a moment ago still draws (t-19515).
export function OfficeRenderer({ ready }: { ready: (make: () => typeof OfficeScene) => void }) {
  useLayoutEffect(() => whenReleased(() => ready(() => OfficeScene)), [ready]);
  return <LoadingPane />;
}
