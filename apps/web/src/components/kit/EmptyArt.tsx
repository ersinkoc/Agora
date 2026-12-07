import type { ReactNode } from 'react';
import type { IconName } from '../Icon';
import { LUCIDE } from '../iconSet';

// The small picture of an empty state (t-3703): a line drawing in the icons' style (round caps, one stroke), theme-aware through
// currentColor and the tokens, never a raster image. Three subjects have a scene of their own (all clear, messages, the board); every other
// one is a quiet sheet of rows with its icon in a tinted disc. Decorative: the empty state's title says what it means.
const SCENES: Partial<Record<IconName, ReactNode>> = {
  // All clear: a check in a disc, with a few small rays.
  check: <>
    <circle cx="48" cy="36" r="18" className="kit-art__tint" />
    <path d="M39 36.5l6 6 12-13" className="kit-art__ink" strokeWidth="3" />
    <path d="M48 8v5M48 59v5M20 36h5M71 36h5M28.2 16.2l3.5 3.5M64.3 52.3l3.5 3.5M28.2 55.8l3.5-3.5M64.3 19.7l3.5-3.5" className="kit-art__soft" />
  </>,
  // Messages: two bubbles, one answering the other.
  chat: <>
    <path d="M14 14h40a4 4 0 0 1 4 4v18a4 4 0 0 1-4 4H30l-9 8v-8h-7a4 4 0 0 1-4-4V18a4 4 0 0 1 4-4z" className="kit-art__sheet" />
    <path d="M20 24h28M20 31h18" className="kit-art__soft" />
    <path d="M44 34h34a4 4 0 0 1 4 4v14a4 4 0 0 1-4 4h-5v7l-8-7H44a4 4 0 0 1-4-4V38a4 4 0 0 1 4-4z" className="kit-art__tint" />
    <path d="M50 43h22M50 49h12" className="kit-art__ink" />
  </>,
  // The board: three columns, the first with a card waiting.
  board: <>
    <rect x="10" y="12" width="22" height="48" rx="4" className="kit-art__sheet" />
    <rect x="37" y="12" width="22" height="34" rx="4" className="kit-art__sheet" />
    <rect x="64" y="12" width="22" height="24" rx="4" className="kit-art__sheet" />
    <rect x="14" y="18" width="14" height="10" rx="2" className="kit-art__tint" />
    <path d="M17 23h8" className="kit-art__ink" />
    <path d="M41 19h14M68 19h14" className="kit-art__soft" />
  </>,
};

export function EmptyArt({ icon, ok }: { icon: IconName; ok?: boolean }) {
  const scene = SCENES[ok ? 'check' : icon];
  return (
    <svg viewBox="0 0 96 72" className="kit-art" aria-hidden="true" fill="none" strokeLinecap="round" strokeLinejoin="round" strokeWidth="2">
      {scene ?? <>
        <rect x="14" y="10" width="60" height="50" rx="6" className="kit-art__sheet" />
        <path d="M24 24h28M24 33h36M24 42h20" className="kit-art__soft" />
        <circle cx="70" cy="50" r="15" className="kit-art__tint" />
        {icon in LUCIDE && <svg x="60" y="40" width="20" height="20" viewBox="0 0 24 24" className="kit-art__ink">
          {LUCIDE[icon as keyof typeof LUCIDE].map(([Tag, attrs], i) => <Tag key={i} {...attrs} />)}
        </svg>}
      </>}
    </svg>
  );
}
