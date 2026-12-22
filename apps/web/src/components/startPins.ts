import { searchFold } from '../searchFold';
import { useState } from 'react';

// The agents a person keeps at the top of the start window's list, in the order they were pinned. By kind, so they are at the top on
// every machine that has them; kept in this browser only.
const KEY = 'start-pins.v1';
const MAX = 50;
const kindOk = (v: unknown): v is string => typeof v === 'string' && /^[a-z0-9][a-z0-9._-]{0,79}$/i.test(v);

export function readPins(): string[] {
  try {
    const all: unknown = JSON.parse(localStorage.getItem(KEY) ?? '[]');
    return Array.isArray(all) ? [...new Set(all.filter(kindOk))].slice(0, MAX) : [];
  } catch { return []; }
}

export function useStartPins(): { pins: readonly string[]; toggle: (kind: string) => void } {
  const [pins, setPins] = useState(readPins);
  const toggle = (kind: string) => {
    // Read again: another window of this browser may have pinned one meanwhile.
    const now = readPins();
    const next = now.includes(kind) ? now.filter((k) => k !== kind) : kindOk(kind) ? [...now, kind].slice(-MAX) : now;
    try { localStorage.setItem(KEY, JSON.stringify(next)); } catch { /* kept until this window closes */ }
    setPins(next);
  };
  return { pins, toggle };
}

/** A name as it is searched: without case or accents, and the Turkish dotless ı read as i, so "cli" finds "CLI" in any language. */
export const foldName = searchFold;
