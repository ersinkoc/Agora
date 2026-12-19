// These details open from Settings, a panel or a deep link. Keep their imports out of the first window.
import { Suspense, type ComponentProps, type ReactNode } from 'react';
import { lazyPart, PartBoundary } from '../components/UpdatedNotice';
import { LoadingPane } from '../shell/LoadingShape';

function Detail({ children }: { children: ReactNode }) {
  return <PartBoundary><Suspense fallback={<LoadingPane />}>{children}</Suspense></PartBoundary>;
}

const LazyDevicePage = lazyPart(() => import('../pages/DevicePage').then(m => ({ default: m.DevicePage })));
export function DevicePage(props: ComponentProps<typeof LazyDevicePage>) {
  return <Detail><LazyDevicePage {...props} /></Detail>;
}

const LazyAuditPage = lazyPart(() => import('../pages/AuditPage').then(m => ({ default: m.AuditPage })));
export function AuditPage(props: ComponentProps<typeof LazyAuditPage>) {
  return <Detail><LazyAuditPage {...props} /></Detail>;
}
