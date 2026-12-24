import { Suspense, type ComponentProps } from 'react';
import { lazyPart, PartBoundary } from './components/UpdatedNotice';
import { loadDemo } from './demoData';
import * as parts from './galleryParts';

const load = () => import('./galleryScreens').then(m => ({ default: m.makeGallery(parts) }));
let prepared: Awaited<ReturnType<typeof load>>['default'] | undefined;

// A direct address waits for the samples beside the fixtures, before the window mounts.
export async function prepareGallery() {
  prepared = (await load()).default;
}

// On later navigation both loads start together. Keep the usual recovery for a missing chunk.
const Later = lazyPart(async () => (await Promise.all([load(), loadDemo()]))[0]);

export function GalleryRoute(props: ComponentProps<typeof Later>) {
  const Screen = prepared ?? Later;
  return <PartBoundary><Suspense fallback={null}><Screen {...props} /></Suspense></PartBoundary>;
}
