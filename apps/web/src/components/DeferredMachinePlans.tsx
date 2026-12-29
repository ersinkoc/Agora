import { Suspense, type ComponentProps } from 'react';
import { t } from '../i18n';
import { lazyPart, PartBoundary } from './UpdatedNotice';

const Plans = lazyPart(() => import('../shell/places/usage').then(module => ({ default: module.MachinesPlans })));
export function MachinePlansPage(props: ComponentProps<typeof import('../shell/places/usage').MachinesPlans>) {
  return <PartBoundary><Suspense fallback={<p role="status" className="text-muted">{t('machine-plans-page-loading')}</p>}><Plans {...props} /></Suspense></PartBoundary>;
}
