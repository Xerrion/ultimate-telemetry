export type ShiftUrgency = 'off' | 'soon' | 'ready' | 'urgent';

/**
 * RPM-band classifier shared by `ShiftOptimizer` (chevron pulse cadence) and
 * `TelemetryDashboard` (backdrop tint). Gated on gear and throttle because
 * the rev band is misleading at part throttle — a driver coasting at high
 * revs is not a shift candidate.
 */
export function shiftUrgency(
  rpm: number | undefined,
  maxRpm: number | undefined,
  gear: number | undefined,
  throttle: number | undefined
): ShiftUrgency {
  if (rpm === undefined || maxRpm === undefined || maxRpm <= 0) return 'off';
  if (gear === undefined || throttle === undefined) return 'off';
  if (gear < 1 || throttle <= 0.4) return 'off';
  const frac = rpm / maxRpm;
  if (frac >= 0.95) return 'urgent';
  if (frac >= 0.9) return 'ready';
  if (frac >= 0.85) return 'soon';
  return 'off';
}

/**
 * Map urgency to the CSS color token consumed by the ambient tint
 * (`--shift-urgency-tint`) layered on top of the backdrop gradient and the
 * topbar. Returns `transparent` when no shift is signalled.
 */
export function urgencyTint(urgency: ShiftUrgency): string {
  switch (urgency) {
    case 'soon': return 'var(--urgency-soon)';
    case 'ready': return 'var(--urgency-ready)';
    case 'urgent': return 'var(--urgency-urgent)';
    default: return 'transparent';
  }
}
