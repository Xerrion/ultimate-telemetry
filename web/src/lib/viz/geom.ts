/**
 * Pure geometry helpers for SVG visualisations. No DOM, no Svelte runes.
 */

export interface Point {
  x: number;
  y: number;
}

export interface BBox {
  minX: number;
  minY: number;
  maxX: number;
  maxY: number;
}

/**
 * Polar → Cartesian. `angleRad` is measured from the +x axis, counter-clockwise
 * in math convention. Because SVG viewports have y growing downward, positive
 * angles will appear to progress **clockwise** when rendered as-is — flip the
 * sign or the y component if you need visual CCW motion.
 */
export function polar(cx: number, cy: number, r: number, angleRad: number): Point {
  return {
    x: cx + r * Math.cos(angleRad),
    y: cy + r * Math.sin(angleRad)
  };
}

/**
 * SVG arc path between two angles (radians) on a circle of radius `r`.
 * `largeArc` is auto-selected from |endAngle - startAngle| > π; sweep = 1.
 */
export function arcPath(
  cx: number,
  cy: number,
  r: number,
  startAngle: number,
  endAngle: number
): string {
  const start = polar(cx, cy, r, startAngle);
  const end = polar(cx, cy, r, endAngle);
  const largeArc = Math.abs(endAngle - startAngle) > Math.PI ? 1 : 0;
  return `M ${start.x} ${start.y} A ${r} ${r} 0 ${largeArc} 1 ${end.x} ${end.y}`;
}

/** Axis-aligned bounding box of `points`. Returns `null` for empty input. */
export function bboxOf(points: Iterable<Point>): BBox | null {
  let minX = Infinity;
  let minY = Infinity;
  let maxX = -Infinity;
  let maxY = -Infinity;
  let seen = false;
  for (const p of points) {
    seen = true;
    if (p.x < minX) minX = p.x;
    if (p.y < minY) minY = p.y;
    if (p.x > maxX) maxX = p.x;
    if (p.y > maxY) maxY = p.y;
  }
  if (!seen) return null;
  return { minX, minY, maxX, maxY };
}

/**
 * Expand `b` so the rendered shape gets `marginFraction` breathing room
 * (e.g. 0.08 = 8%). Preserves aspect by squaring to `max(w, h)` first, then
 * applying the fractional margin uniformly. The returned bbox is **always
 * square**: consumers should render into a square viewport or letterbox the
 * result themselves.
 */
export function padBBox(b: BBox, marginFraction: number): BBox {
  const w = b.maxX - b.minX;
  const h = b.maxY - b.minY;
  const cx = (b.minX + b.maxX) / 2;
  const cy = (b.minY + b.maxY) / 2;
  const side = Math.max(w, h);
  const half = (side / 2) * (1 + marginFraction);
  return {
    minX: cx - half,
    minY: cy - half,
    maxX: cx + half,
    maxY: cy + half
  };
}

/**
 * Map `p` from world coords inside `b` into an SVG viewport `[0..vw, 0..vh]`,
 * flipping Y (SVG y grows downward; telemetry y typically grows upward).
 * A zero-width or zero-height bbox is treated as a single point at the viewport center.
 */
export function projectToViewport(p: Point, b: BBox, vw: number, vh: number, flipY: boolean = true): Point {
  const w = b.maxX - b.minX;
  const h = b.maxY - b.minY;
  const x = w === 0 ? vw / 2 : ((p.x - b.minX) / w) * vw;
  const yNorm = h === 0 ? 0.5 : (p.y - b.minY) / h;
  return { x, y: flipY ? vh - yNorm * vh : yNorm * vh };
}
