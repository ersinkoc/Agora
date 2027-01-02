// The phone's screens in a part of their own (t-15604): a computer does not wait for them. A window as narrow as a phone fetches them before
// its first drawing (`prepareWindow`); any other once it is drawn and idle, so making it narrow finds them there.
import { deferredPart } from '../components/deferredPart';

const phone = deferredPart(() => import('./Phone'));

export const preloadPhone = phone.preload;
export const PhoneHome = phone.part('PhoneHome', { screen: true });
export const PhoneAgent = phone.part('PhoneAgent', { screen: true });
export const PhoneDetails = phone.part('PhoneDetails', { screen: true });
export const PhoneReview = phone.part('PhoneReview', { screen: true });
export const PhoneOffice = phone.part('PhoneOffice', { screen: true });
export const PhonePreview = phone.part('PhonePreview', { screen: true });
