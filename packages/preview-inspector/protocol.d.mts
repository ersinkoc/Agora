export const BRIDGE: 'preview-inspect';
export const VERSION: 1;
export const BOOTSTRAP_MS: 2000;
export const SELECTION_MS: 60000;
export const MAX_ROLE_BYTES: 64;
export const MAX_SELECTOR_BYTES: 2048;
export const MAX_TEXT_BYTES: 4096;
export const MAX_PATH_BYTES: 2048;
export const MAX_COORDINATE: 1000000;
export const MAX_MESSAGES_PER_SECOND: 10;
export type InspectionReason = 'cancelled' | 'timeout' | 'navigation' | 'unsupported' | 'invalid' | 'rate_limited' | 'disposed';

export interface InspectionElement {
  tag: string;
  role: string | null;
  selector: string | null;
  text: string | null;
  textTruncated: boolean;
  path: string;
  pathTruncated: boolean;
  rect: { x: number; y: number; width: number; height: number };
}

export interface InspectionIdentity {
  bridge: typeof BRIDGE;
  version: typeof VERSION;
  session: string;
  generation: number;
}

export interface InspectionDocument extends InspectionIdentity {
  document: string;
}

export type InspectionMessage =
  | (InspectionIdentity & { type: 'hello' })
  | (InspectionDocument & { type: 'ready' | 'connect' | 'armed' | 'cancel' })
  | (InspectionDocument & { type: 'selected'; element: InspectionElement })
  | (InspectionDocument & { type: 'ended'; reason: InspectionReason });

export function isPreviewInspectionWindowMessage(value: unknown): boolean;
export function validatePreviewInspectionMessage(value: unknown): value is InspectionMessage;
export function validTag(value: unknown): value is string;
export function inspectionNonce(): string;
export function inspectionRateGate(): () => boolean;
export function closeInspectionPorts(ports: readonly MessagePort[]): void;
