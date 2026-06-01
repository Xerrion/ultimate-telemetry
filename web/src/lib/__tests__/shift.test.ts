import { describe, it, expect } from 'vitest';
import { shiftUrgency, urgencyTint, type ShiftUrgency } from '../shift';

describe('shiftUrgency', () => {
  const at = (frac: number) => Math.round(8000 * frac);

  it.each<[string, Parameters<typeof shiftUrgency>, ShiftUrgency]>([
    ['below band',          [at(0.84), 8000, 3, 1.0], 'off'],
    ['soon at 0.85',        [at(0.85), 8000, 3, 1.0], 'soon'],
    ['ready at 0.90',       [at(0.90), 8000, 3, 1.0], 'ready'],
    ['urgent at 0.95',      [at(0.95), 8000, 3, 1.0], 'urgent'],
    ['coasting (low throttle) suppresses', [at(0.97), 8000, 3, 0.3], 'off'],
    ['neutral gear suppresses',            [at(0.97), 8000, 0, 1.0], 'off'],
    ['reverse suppresses',                 [at(0.97), 8000, -1, 1.0], 'off'],
    ['missing rpm',         [undefined, 8000, 3, 1.0], 'off'],
    ['missing maxRpm',      [at(0.97), undefined, 3, 1.0], 'off'],
    ['zero maxRpm',         [at(0.97), 0, 3, 1.0], 'off'],
    ['missing gear',        [at(0.97), 8000, undefined, 1.0], 'off'],
    ['missing throttle',    [at(0.97), 8000, 3, undefined], 'off'],
  ])('%s', (_label, args, expected) => {
    expect(shiftUrgency(...args)).toBe(expected);
  });
});

describe('urgencyTint', () => {
  it.each<[ShiftUrgency, string]>([
    ['off', 'transparent'],
    ['soon', 'var(--urgency-soon)'],
    ['ready', 'var(--urgency-ready)'],
    ['urgent', 'var(--urgency-urgent)'],
  ])('%s -> %s', (urgency, tint) => {
    expect(urgencyTint(urgency)).toBe(tint);
  });
});
