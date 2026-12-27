import { deferredPart } from '../components/deferredPart';

// The two window layouts pass this component to Office. Importing deferredPart in Office
// would also split the window's shared dependencies into smaller, costlier chunks.
const renderer = deferredPart(() => import('./OfficeRenderer'));
export const preloadRenderer = renderer.preload;
export const Renderer = renderer.part('OfficeRenderer');
