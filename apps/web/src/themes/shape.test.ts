import { describe, expect, it } from 'vitest';
import {
  CORNER_RADII,
  DEFAULT_SHAPE,
  mergeShape,
  readRemoteShape,
  readShapeChoice,
  resolveRadii,
  roomAttr,
  shapeRadii,
  writeShapeSync,
} from './shape';

const CUSTOM_RADII = { 'radius-xs': '5px', 'radius-s': '8px', 'radius-m': '12px', 'radius-l': '18px' };

describe('themes/shape', () => {
  it('defaults to following the theme', () => {
    expect(DEFAULT_SHAPE).toEqual({ corners: 'theme', room: 'theme', at: 0 });
    expect(shapeRadii('theme')).toBeUndefined();
    expect(resolveRadii('theme', CUSTOM_RADII)).toEqual(CUSTOM_RADII);
    expect(roomAttr('theme')).toBeUndefined();
  });

  it('restores the earlier look with round + roomy', () => {
    expect(resolveRadii('round', CUSTOM_RADII)).toEqual({
      'radius-xs': '8px',
      'radius-s': '12px',
      'radius-m': '14px',
      'radius-l': '20px',
    });
    expect(roomAttr('roomy')).toBe('roomy');
  });

  it('applies sharp, balanced and compact presets', () => {
    expect(resolveRadii('sharp', CUSTOM_RADII)).toEqual({
      'radius-xs': '0px',
      'radius-s': '2px',
      'radius-m': '2px',
      'radius-l': '3px',
    });
    expect(resolveRadii('balanced', CUSTOM_RADII)).toEqual({
      'radius-xs': '4px',
      'radius-s': '6px',
      'radius-m': '8px',
      'radius-l': '10px',
    });
    expect(roomAttr('compact')).toBe('compact');
  });

  it('reads malformed local values safely as theme defaults', () => {
    expect(readShapeChoice(null)).toEqual(DEFAULT_SHAPE);
    expect(readShapeChoice('sharp')).toEqual(DEFAULT_SHAPE);
    expect(readShapeChoice([])).toEqual(DEFAULT_SHAPE);
    expect(readShapeChoice({ corners: 'pill', room: 'huge', at: -5 })).toEqual(DEFAULT_SHAPE);
    expect(readShapeChoice({ corners: 'balanced', room: 'huge', at: 123 })).toEqual({
      corners: 'balanced',
      room: 'theme',
      at: 123,
    });
  });

  it('reads remote sync entries strictly and ignores invalid shapes', () => {
    expect(readRemoteShape(undefined)).toBeUndefined();
    expect(readRemoteShape({ corners: 'balanced' })).toBeUndefined();
    expect(readRemoteShape({ corners: 'bogus', room: 'compact', at: 10 })).toBeUndefined();
    expect(readRemoteShape({ corners: 'round', room: 'roomy', at: 42 })).toEqual({
      corners: 'round',
      room: 'roomy',
      at: 42,
    });
  });

  it('merges by newest timestamp and prefers remote on a tie', () => {
    const local = { corners: 'sharp' as const, room: 'compact' as const, at: 100 };
    expect(mergeShape(local, undefined)).toEqual({ choice: local, fromRemote: false });
    expect(mergeShape(local, { corners: 'round', room: 'roomy', at: 99 })).toEqual({
      choice: local,
      fromRemote: false,
    });
    expect(mergeShape(local, { corners: 'round', room: 'roomy', at: 100 })).toEqual({
      choice: { corners: 'round', room: 'roomy', at: 100 },
      fromRemote: true,
    });
    expect(mergeShape(local, { corners: 'balanced', room: 'theme', at: 200 })).toEqual({
      choice: { corners: 'balanced', room: 'theme', at: 200 },
      fromRemote: true,
    });
  });

  it('writes canonical sync objects', () => {
    expect(writeShapeSync({ corners: 'balanced', room: 'compact', at: 77 })).toEqual({
      corners: 'balanced',
      room: 'compact',
      at: 77,
    });
  });
});
