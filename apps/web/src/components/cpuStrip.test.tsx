// @vitest-environment jsdom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { beforeEach, describe, expect, it } from 'vitest';
import { setLanguage } from '../i18n';
import { CpuStrip } from './CpuStrip';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
const draw = (history?: readonly number[]) => {
  const host = document.createElement('div');
  document.body.append(host);
  act(() => createRoot(host).render(<CpuStrip history={history} />));
  return host;
};

describe('the processor strip', () => {
  beforeEach(() => setLanguage('en'));

  it('draws nothing for fewer than two readings', () => {
    expect(draw(undefined).querySelector('[data-cpu-strip]')).toBeNull();
    expect(draw([120]).querySelector('[data-cpu-strip]')).toBeNull();
  });

  it('draws a bar for each reading, newest at the right, and says now and most in words', () => {
    const host = draw([10, 300, 120]);
    const bars = host.querySelectorAll('rect');
    expect(bars.length).toBe(3);
    expect(Number(bars[2]!.getAttribute('x'))).toBeGreaterThan(Number(bars[0]!.getAttribute('x')));
    expect(Number(bars[1]!.getAttribute('height'))).toBeGreaterThan(Number(bars[0]!.getAttribute('height')));
    expect(host.querySelector('[role=img]')?.getAttribute('aria-label')).toBe('Processor use over the last 3 readings: now 12%, most 30%');
  });

  it('keeps an idle agent flat: the scale never drops below a tenth of the machine', () => {
    const bars = draw([1, 2, 3]).querySelectorAll('rect');
    expect(Number(bars[2]!.getAttribute('height'))).toBeLessThan(1.5);
  });

  it('says it in Turkish', () => {
    setLanguage('tr');
    expect(draw([10, 20]).querySelector('[role=img]')?.getAttribute('aria-label')).toContain('Son 2 okumada');
  });
});
