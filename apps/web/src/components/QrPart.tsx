import { latePart } from './UpdatedNotice';

/** The QR code of an address, fetched when a page that has one is opened. If it does not come, its square says so: the address stands beside it. */
export const QrAddress = latePart(() => import('./QrAddress'), { small: 'w-36 min-h-36 flex-none content-center' });
