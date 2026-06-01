export interface WheelState {
  speedRps?: number;
  slipRatio?: number;
  surfaceTempC?: number;
  brakeTempC?: number;
  tirePressureKpa?: number;
}

export interface Wheels {
  fl?: WheelState;
  fr?: WheelState;
  rl?: WheelState;
  rr?: WheelState;
}

export interface Motion {
  accelX?: number;
  accelY?: number;
  accelZ?: number;
  velX?: number;
  velY?: number;
  velZ?: number;
  yaw?: number;
  pitch?: number;
  roll?: number;
}

export interface Session {
  lap?: number;
  lapTimeMs?: number;
  bestLapMs?: number;
  lastLapMs?: number;
  position?: number;
}

export interface Position {
  x: number;
  y: number;
  z: number;
}

export interface Fuel {
  /** Remaining fuel as a fraction of capacity, 0..1. */
  fraction: number;
  capacityL?: number;
  usedL?: number;
}

export type SlipConvention = 'sim' | 'f1' | 'forzaNormalized';

export interface TelemetryFrame {
  source: string;
  timestampMs: number;
  slipConvention: SlipConvention;
  speedMps?: number;
  rpm?: number;
  maxRpm?: number;
  gear?: number;
  throttle?: number;
  brake?: number;
  clutch?: number;
  steering?: number;
  /** F1 25: rev-lights "fill" percent, 0..100. */
  revLightsPercent?: number;
  /** F1 25: 15-bit LED bitfield; bit 0 = leftmost LED, bit 14 = rightmost. */
  revLightsBitValue?: number;
  /** F1 25: gear the game suggests engaging (1..8). Absent = no suggestion. */
  suggestedGear?: number;
  motion?: Motion;
  wheels?: Wheels;
  session?: Session;
  position?: Position;
  fuel?: Fuel;
}

export type ConnectionStatus = 'connecting' | 'open' | 'closed' | 'error';
