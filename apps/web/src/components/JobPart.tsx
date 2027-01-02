import type { ComponentType } from 'react';
import { lazyPart } from './UpdatedNotice';

/** A part of Jobs: a person waits for the list, so its place says at the first failure that it did not come. */
// `any` is React.lazy's own component bound.
export const jobPart = <T extends ComponentType<any>>(load: () => Promise<{ default: T }>) => lazyPart(load, true);
