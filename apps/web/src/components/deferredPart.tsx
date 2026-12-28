// A place of the window as a part of its own (t-15604): its code is fetched once the window is drawn and the browser is idle, or at the
// latest when it is opened. Drawn at once when it is in; until then its room is kept (`LoadingPane`, nothing for 300 ms). A part whose file is
// gone (the hub was updated) says so in its place (`PartBoundary`).
import { Suspense, useState, type ComponentProps, type ComponentType, type ReactNode } from 'react';
import { quietly } from '../net/preloadError';
import { LoadingPane } from '../shell/LoadingShape';
import { lazyPart, PartBoundary } from './UpdatedNotice';

// `any` is lazy's own bound: a component of any props.
type Parts<M> = { [K in keyof M]: M[K] extends ComponentType<any> ? K : never }[keyof M];

export function deferredPart<M extends object>(load: () => Promise<M>) {
  let ready: M | undefined;
  let loading: Promise<void> | undefined;
  const fetched = async (): Promise<M> => {
    const m = await load() as M | undefined;
    if (!m) throw new Error('the part loaded as an empty module');
    return (ready = m);
  };
  return {
    /** Fetches the part ahead of its first draw. A fetch that fails says nothing: the draw tries again, and says it then. */
    preload: (): Promise<void> => (loading ??= quietly(fetched).then(() => {}, () => { loading = undefined; })),
    /** One of its components, with the component's own props. `screen`: it is all there is on the page. `around`: what stands around the
     *  kept room, or around the words that the part is gone, for a component that is a window over the page. */
    part<K extends Parts<M>>(name: K, { fallback = <LoadingPane />, screen, around = (content) => content }: { fallback?: ReactNode; screen?: boolean;
      around?: (content: ReactNode, props: ComponentProps<M[K] extends ComponentType<any> ? M[K] : never>) => ReactNode } = {}) {
      type C = M[K] extends ComponentType<any> ? M[K] : never;
      const Later = lazyPart(() => fetched().then((m) => ({ default: m[name] as ComponentType<any> })));
      return function Part(props: ComponentProps<C>) {
        // Chosen once for as long as it is shown: a part that comes in meanwhile must not start it anew, with what the person typed in it.
        const [Shown] = useState<ComponentType<any>>(() => (ready ? ready[name] as ComponentType<any> : Later));
        return <PartBoundary screen={screen} around={(note) => around(note, props)}><Suspense fallback={around(fallback, props)}><Shown {...props} /></Suspense></PartBoundary>;
      };
    },
  };
}
