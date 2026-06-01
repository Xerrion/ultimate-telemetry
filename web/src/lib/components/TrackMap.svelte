<script lang="ts">
  import { onDestroy, untrack } from 'svelte';
  import { Canvas, T } from '@threlte/core';
  import { OrbitControls } from '@threlte/extras';
  import {
    BufferAttribute,
    BufferGeometry,
    CatmullRomCurve3,
    Color,
    TubeGeometry,
    Vector3,
    type PerspectiveCamera
  } from 'three';
  import type { Position } from '../telemetry';
  import { slipColor } from '../viz/color';

  interface Props {
    position: Position | undefined;
    lap: number | undefined;
    slipMag: number | undefined;
  }

  const { position, lap, slipMag }: Props = $props();

  interface Sample3 { x: number; y: number; z: number; slip: number; }

  // Real track elevation is ~1-2% of lap length; exaggerate Y so corners
  // and hills are legible without zooming. Applied only to position.y.
  const Y_SCALE = 8;
  const SAMPLE_EVERY = 6;
  const ACTIVE_CAP = 6000;
  const TUBE_RADIAL = 6;
  // Wear overlay sits visually "on top of" the master ribbon: thinner than
  // the recon line and lifted a touch in Y to avoid z-fighting with the
  // ribbon's top surface.
  const OVERLAY_TUBE_RADIUS = 0.7;
  const OVERLAY_Y_OFFSET = 0.5;
  // Recon line is throwaway scouting visual rendered during the first lap
  // until the master ribbon is built; deliberately thin so it doesn't read
  // as "the track".
  const RECON_TUBE_RADIUS = 0.5;

  // Master ribbon ("the track"): a flat-to-ground 12 m wide ribbon with
  // visible side walls. Half-width and thickness are in world metres.
  const RIBBON_HALF_WIDTH = 6;
  const RIBBON_THICKNESS = 2;
  // Brand orange (matches dashboard accent) - intentionally not the
  // reference's red so the widget reads as part of this UI's palette.
  const RIBBON_COLOR = 0xff7a18;
  // If the first and last recon samples land within this XZ distance, treat
  // the lap as a closed loop and weld the ribbon ends; otherwise leave open
  // (out-lap into pit, partial recon, etc.).
  const CLOSURE_THRESHOLD = 50;

  let active = $state.raw<Sample3[]>([]);
  let activeGeometry = $state.raw<TubeGeometry | null>(null);
  let ghostGeometry = $state.raw<TubeGeometry | null>(null);

  let reconLap: number | undefined = $state.raw(undefined);
  let reconSamples = $state.raw<Sample3[]>([]);
  let reconGeometry = $state.raw<TubeGeometry | null>(null);

  let masterGeometry = $state.raw<BufferGeometry | null>(null);
  let masterCentroid = $state.raw<[number, number, number] | null>(null);

  // Plain let: read synchronously inside the sample-appender effect; no
  // other consumer needs reactivity here.
  let frameCounter = 0;
  let prevLap: number | undefined = undefined;

  function paintTubeSlip(geom: TubeGeometry, samples: Sample3[], tubularSegments: number): void {
    // TubeGeometry emits (tubularSegments+1) rings of (radialSegments+1)
    // verts; tint every vertex in a ring with the slip color of the source
    // sample so the tube reads as per-segment slip without an extra material.
    const ringVerts = TUBE_RADIAL + 1;
    const ringCount = tubularSegments + 1;
    const colors = new Float32Array(ringCount * ringVerts * 3);
    const c = new Color();
    const lastSample = samples.length - 1;
    for (let i = 0; i < ringCount; i++) {
      const sampleIdx = Math.min(lastSample, Math.round((i / tubularSegments) * lastSample));
      c.set(slipColor(samples[sampleIdx].slip));
      for (let j = 0; j < ringVerts; j++) {
        const off = (i * ringVerts + j) * 3;
        colors[off] = c.r;
        colors[off + 1] = c.g;
        colors[off + 2] = c.b;
      }
    }
    geom.setAttribute('color', new BufferAttribute(colors, 3));
  }

  function buildTube(
    samples: Sample3[],
    radius: number,
    yOffset: number,
    paintSlip: boolean
  ): TubeGeometry | null {
    if (samples.length < 2) return null;
    const pts = samples.map((s) => new Vector3(s.x, s.y * Y_SCALE + yOffset, s.z));
    const curve = new CatmullRomCurve3(pts);
    const tubularSegments = Math.max(1, samples.length - 1);
    const geom = new TubeGeometry(curve, tubularSegments, radius, TUBE_RADIAL, false);
    if (paintSlip) paintTubeSlip(geom, samples, tubularSegments);
    return geom;
  }

  function buildOverlayTube(samples: Sample3[]): TubeGeometry | null {
    return buildTube(samples, OVERLAY_TUBE_RADIUS, OVERLAY_Y_OFFSET, true);
  }

  function buildReconTube(samples: Sample3[]): TubeGeometry | null {
    return buildTube(samples, RECON_TUBE_RADIUS, 0, false);
  }

  interface MasterRibbon {
    geom: BufferGeometry;
    centroid: [number, number, number];
  }

  function buildMasterRibbon(samples: Sample3[]): MasterRibbon | null {
    if (samples.length < 2) return null;

    const n = samples.length;
    const pts: Vector3[] = new Array(n);
    for (let i = 0; i < n; i++) {
      pts[i] = new Vector3(samples[i].x, samples[i].y * Y_SCALE, samples[i].z);
    }

    // Closure: XZ-plane only because pit-lane elevation diffs can fool a 3D
    // distance test on otherwise-closed laps.
    const dxClose = pts[n - 1].x - pts[0].x;
    const dzClose = pts[n - 1].z - pts[0].z;
    const isClosed = Math.hypot(dxClose, dzClose) < CLOSURE_THRESHOLD;

    // Four vertices per sample: top-left, top-right, bottom-left, bottom-right.
    const positions = new Float32Array(n * 4 * 3);
    const up = new Vector3(0, 1, 0);
    const tangent = new Vector3();
    const lateral = new Vector3();

    for (let i = 0; i < n; i++) {
      // Central difference for interior; one-sided at endpoints when open,
      // wrap-around when closed. Guarantees a non-degenerate tangent at
      // samples.length === 2 (one-sided difference at both ends → the same
      // non-zero vector → no NaN).
      let prevIdx: number;
      let nextIdx: number;
      if (isClosed) {
        prevIdx = (i - 1 + n) % n;
        nextIdx = (i + 1) % n;
      } else {
        prevIdx = i === 0 ? 0 : i - 1;
        nextIdx = i === n - 1 ? n - 1 : i + 1;
      }
      tangent.subVectors(pts[nextIdx], pts[prevIdx]);
      if (tangent.lengthSq() === 0) {
        // Coincident neighbours (degenerate sample run); fall back to world +X
        // so lateral stays defined.
        tangent.set(1, 0, 0);
      } else {
        tangent.normalize();
      }
      // Lateral is the horizontal perpendicular: tangent × worldUp. This
      // keeps the ribbon flat to ground regardless of track banking, which
      // is the entire point of not using Frenet frames here.
      lateral.crossVectors(tangent, up);
      if (lateral.lengthSq() === 0) {
        // Tangent parallel to up (vertical motion) - effectively impossible
        // for a racing car, but degenerate-safe so normals don't go NaN.
        lateral.set(1, 0, 0);
      } else {
        lateral.normalize();
      }

      const p = pts[i];
      const lx = lateral.x * RIBBON_HALF_WIDTH;
      const lz = lateral.z * RIBBON_HALF_WIDTH;
      const base = i * 12;
      // 0 top-left
      positions[base + 0] = p.x + lx;
      positions[base + 1] = p.y;
      positions[base + 2] = p.z + lz;
      // 1 top-right
      positions[base + 3] = p.x - lx;
      positions[base + 4] = p.y;
      positions[base + 5] = p.z - lz;
      // 2 bottom-left
      positions[base + 6] = p.x + lx;
      positions[base + 7] = p.y - RIBBON_THICKNESS;
      positions[base + 8] = p.z + lz;
      // 3 bottom-right
      positions[base + 9] = p.x - lx;
      positions[base + 10] = p.y - RIBBON_THICKNESS;
      positions[base + 11] = p.z - lz;
    }

    // Strips: top surface + outer wall + inner wall. Bottom is never visible
    // from the top-down camera so we skip it. Windings chosen so that the
    // computed face normal points outward (top: +Y, outer wall: +lateral,
    // inner wall: -lateral); computeVertexNormals then averages smoothly.
    const segs = isClosed ? n : n - 1;
    const indices = new Uint32Array(segs * 18);
    let k = 0;
    for (let i = 0; i < segs; i++) {
      const a = i * 4;
      const b = ((i + 1) % n) * 4;
      // Top strip (faces +Y)
      indices[k++] = a + 0; indices[k++] = b + 1; indices[k++] = a + 1;
      indices[k++] = a + 0; indices[k++] = b + 0; indices[k++] = b + 1;
      // Outer wall (left, faces +lateral)
      indices[k++] = a + 0; indices[k++] = a + 2; indices[k++] = b + 0;
      indices[k++] = a + 2; indices[k++] = b + 2; indices[k++] = b + 0;
      // Inner wall (right, faces -lateral)
      indices[k++] = a + 1; indices[k++] = b + 1; indices[k++] = a + 3;
      indices[k++] = a + 3; indices[k++] = b + 1; indices[k++] = b + 3;
    }

    const geom = new BufferGeometry();
    geom.setAttribute('position', new BufferAttribute(positions, 3));
    geom.setIndex(new BufferAttribute(indices, 1));
    geom.computeVertexNormals();
    geom.computeBoundingBox();
    const c = new Vector3();
    geom.boundingBox!.getCenter(c);
    return { geom, centroid: [c.x, c.y, c.z] };
  }

  // Lap-driven phase transitions: initialise reconLap on the first observed
  // lap; on the first lap-number increment after mount, build the master
  // ribbon from accumulated recon samples; thereafter perform the standard
  // active→ghost rollover on each lap increment.
  // NOTE: declared before the sample-appender so it flushes first within a
  // single tick — the appender then sees the correct phase (recon vs overlay)
  // when both `lap` and `position` update on the same telemetry frame.
  $effect(() => {
    const currentLap = lap;
    const prev = prevLap;
    prevLap = currentLap;
    if (currentLap === undefined) return;

    let currentReconLap = untrack(() => reconLap);
    if (currentReconLap === undefined) {
      reconLap = currentLap;
      currentReconLap = currentLap;
    }

    const hasMaster = untrack(() => masterGeometry) !== null;

    if (!hasMaster && currentLap > currentReconLap) {
      const samples = untrack(() => reconSamples);
      const built = buildMasterRibbon(samples);
      if (built !== null) {
        masterGeometry = built.geom;
        masterCentroid = built.centroid;
        untrack(() => reconGeometry)?.dispose();
        reconGeometry = null;
        reconSamples = [];
      }
      return;
    }

    if (!hasMaster) return;
    if (prev === undefined || currentLap === prev) return;
    const currentActive = untrack(() => active);
    if (currentActive.length === 0) return;
    const newGhost = buildOverlayTube(currentActive);
    untrack(() => ghostGeometry)?.dispose();
    untrack(() => activeGeometry)?.dispose();
    ghostGeometry = newGhost;
    active = [];
    activeGeometry = null;
  });

  // Sample append + geometry rebuild. Branches on phase: pre-master writes
  // into the recon buffer (thin grey live line), post-master writes into the
  // active overlay buffer (slip-colored thin tube on top of the ribbon).
  $effect(() => {
    if (position === undefined) return;
    const px = position.x;
    const py = position.y;
    const pz = position.z;
    const slip = slipMag ?? 0;
    const counter = frameCounter + 1;
    frameCounter = counter;
    if (counter % SAMPLE_EVERY !== 0) return;

    const sample: Sample3 = { x: px, y: py, z: pz, slip };
    const hasMaster = untrack(() => masterGeometry) !== null;

    if (!hasMaster) {
      const currentRecon = untrack(() => reconSamples);
      const next = currentRecon.concat(sample);
      if (next.length > ACTIVE_CAP) next.splice(0, next.length - ACTIVE_CAP);
      reconSamples = next;
      untrack(() => reconGeometry)?.dispose();
      reconGeometry = buildReconTube(next);
      return;
    }

    const currentActive = untrack(() => active);
    const next = currentActive.concat(sample);
    if (next.length > ACTIVE_CAP) next.splice(0, next.length - ACTIVE_CAP);
    active = next;
    untrack(() => activeGeometry)?.dispose();
    activeGeometry = buildOverlayTube(next);
  });

  // Component remount (widget toggle, layout change) resets all state and
  // rebuilds the master ribbon on the next recon lap. Acceptable v1.
  onDestroy(() => {
    activeGeometry?.dispose();
    ghostGeometry?.dispose();
    reconGeometry?.dispose();
    masterGeometry?.dispose();
  });

  const headPosition = $derived.by<[number, number, number] | null>(() => {
    if (position === undefined) return null;
    return [position.x, position.y * Y_SCALE, position.z];
  });

  const cameraTarget = $derived<[number, number, number]>(masterCentroid ?? [0, 0, 0]);

  const distanceKm = $derived.by(() => {
    // Lap 1 (recon): samples accumulate in reconSamples; active is still []. Read
    // from whichever buffer the current phase is writing to so the HUD doesn't
    // freeze at 0.00 km until the master ribbon is built.
    const source = masterGeometry === null ? reconSamples : active;
    if (source.length < 2) return 0;
    let total = 0;
    for (let i = 1; i < source.length; i++) {
      const dx = source[i].x - source[i - 1].x;
      const dz = source[i].z - source[i - 1].z;
      total += Math.hypot(dx, dz);
    }
    return total / 1000;
  });
</script>

{#if position !== undefined}
  <div class="trackmap card">
    <div class="overlay mono">
      lap {lap ?? '—'} · {distanceKm.toFixed(2)} km
    </div>
    <div class="canvas-wrap">
      <Canvas>
        <T.PerspectiveCamera
          makeDefault
          position={[0, 500, 0.001]}
          fov={50}
          near={1}
          far={10000}
          oncreate={(ref: PerspectiveCamera) => ref.lookAt(0, 0, 0)}
        />
        <!-- tiny Z avoids degenerate up-vector when looking straight down (-Y parallel to up) -->
        <OrbitControls
          enablePan
          enableZoom
          enableRotate
          enableDamping
          dampingFactor={0.08}
          minDistance={20}
          maxDistance={3000}
          target={cameraTarget}
        />
        <T.AmbientLight intensity={0.55} />
        <T.DirectionalLight position={[200, 400, 100]} intensity={0.85} />
        <T.GridHelper args={[4000, 80, 0x1c2128, 0x12161c]} />
        {#if masterGeometry !== null}
          <T.Mesh geometry={masterGeometry}>
            <T.MeshStandardMaterial
              color={RIBBON_COLOR}
              metalness={0.1}
              roughness={0.7}
              flatShading={false}
            />
          </T.Mesh>
        {/if}
        {#if reconGeometry !== null}
          <T.Mesh geometry={reconGeometry}>
            <T.MeshStandardMaterial color={0x6b7280} roughness={0.9} />
          </T.Mesh>
        {/if}
        {#if activeGeometry !== null}
          <T.Mesh geometry={activeGeometry}>
            <T.MeshStandardMaterial
              vertexColors
              roughness={0.55}
              metalness={0.15}
              emissive={0x140a00}
              emissiveIntensity={0.25}
            />
          </T.Mesh>
        {/if}
        {#if ghostGeometry !== null}
          <T.Mesh geometry={ghostGeometry}>
            <T.MeshStandardMaterial
              color={0x4a5160}
              transparent
              opacity={0.32}
              roughness={1}
            />
          </T.Mesh>
        {/if}
        {#if headPosition !== null}
          <T.Mesh position={headPosition}>
            <T.SphereGeometry args={[2, 16, 16]} />
            <T.MeshStandardMaterial
              color={0xff7a18}
              emissive={0xff7a18}
              emissiveIntensity={1.4}
            />
          </T.Mesh>
        {/if}
      </Canvas>
    </div>
  </div>
{/if}

<style>
  .trackmap {
    position: relative;
    /* Round-graphic pattern: size to the smaller cell dimension so the
       map stays square and grows with the cell without dragging the row
       to viewport height. Centred horizontally inside the cell. */
    width: min(100cqw, 100cqh);
    height: min(100cqw, 100cqh);
    margin: 0 auto;
    padding: var(--space-2);
    box-sizing: border-box;
  }
  .canvas-wrap {
    position: absolute;
    inset: var(--space-2);
    border-radius: inherit;
    overflow: hidden;
  }
  .overlay {
    position: absolute;
    top: var(--space-3);
    left: var(--space-3);
    font-size: clamp(0.55rem, 2cqi, 0.8rem);
    letter-spacing: 0.16em;
    text-transform: uppercase;
    color: var(--text-dim);
    pointer-events: none;
    z-index: 1;
    text-shadow: 0 0 6px rgba(11, 13, 16, 0.9);
  }
</style>
