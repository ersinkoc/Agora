import { useLayoutEffect } from 'react';
import { OfficeScene } from './scene';

// Only a mounted 3D view receives the constructor. The Office keeps its selection across Plan and 3D.
export function OfficeRenderer({ ready }: { ready: (make: () => typeof OfficeScene) => void }) {
  useLayoutEffect(() => ready(() => OfficeScene), [ready]);
  return null;
}
