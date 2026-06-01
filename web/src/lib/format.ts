/** Discrete gear label: numeric forward, `N`eutral for 0, `R`everse for negative, em dash for missing. */
export function gearLabel(gear: number | undefined): string {
  if (gear === undefined) return '—';
  if (gear === 0) return 'N';
  if (gear < 0) return 'R';
  return String(gear);
}

/** Lap-time formatter: `M:SS.mmm`, em dash for missing. */
export function fmtLap(ms: number | undefined): string {
  if (ms === undefined) return '—';
  const totalSec = ms / 1000;
  const min = Math.floor(totalSec / 60);
  const sec = totalSec - min * 60;
  return `${min}:${sec.toFixed(3).padStart(6, '0')}`;
}
