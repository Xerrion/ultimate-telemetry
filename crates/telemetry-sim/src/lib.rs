use std::time::{Duration, SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use telemetry_core::{
    AdapterError, FrameStream, Fuel, Motion, Position, Session, SlipConvention, TelemetryAdapter,
    TelemetryFrame, WheelState, Wheels,
};
use tokio_util::sync::CancellationToken;

const MAX_RPM: f32 = 8000.0;
const IDLE_RPM: f32 = 800.0;
const GEAR_RATIOS: [f32; 6] = [3.5, 2.4, 1.8, 1.4, 1.1, 0.9];
const LAP_DURATION_S: f32 = 60.0;
const WHEEL_RADIUS_M: f32 = 0.33;
const RPM_SMOOTHING: f32 = 0.25;

const TRACK_LENGTH_M: f32 = 2400.0;
const TRACK_X_AMPLITUDE_M: f32 = 600.0;
const TRACK_Z_AMPLITUDE_M: f32 = 400.0;
const TRACK_Z_PHASE: f32 = 0.7;

const FUEL_CAPACITY_L: f32 = 60.0;
const FUEL_THROTTLE_DRAIN_L_PER_S: f32 = 0.04;
const FUEL_RPM_DRAIN_L_PER_S: f32 = 0.01;

const LAST_LAP_EMIT_WINDOW_MS: u64 = 1000;

const DEFAULT_TICK_HZ: u32 = 60;
const NANOS_PER_SEC: u64 = 1_000_000_000;

pub struct SimAdapter {
    tick_hz: u32,
}

impl SimAdapter {
    pub const SOURCE_ID: &'static str = "sim";

    pub fn new(tick_hz: u32) -> Self {
        let tick_hz = if tick_hz == 0 {
            DEFAULT_TICK_HZ
        } else {
            tick_hz
        };
        Self { tick_hz }
    }
}

impl Default for SimAdapter {
    fn default() -> Self {
        Self::new(DEFAULT_TICK_HZ)
    }
}

#[derive(Debug)]
struct SimState {
    gear: i8,
    current_rpm: f32,
    lap: u32,
    lap_start_s: f32,
    best_lap_ms: Option<u32>,
    path_param: f32,
    fuel_fraction: f32,
    last_lap_ms: Option<u32>,
    last_lap_emit_until: Option<u64>,
}

impl SimState {
    fn new() -> Self {
        Self {
            gear: 1,
            current_rpm: IDLE_RPM,
            lap: 1,
            lap_start_s: 0.0,
            best_lap_ms: None,
            path_param: 0.0,
            fuel_fraction: 1.0,
            last_lap_ms: None,
            last_lap_emit_until: None,
        }
    }
}

#[async_trait]
impl TelemetryAdapter for SimAdapter {
    async fn start(&mut self, cancel: CancellationToken) -> Result<FrameStream, AdapterError> {
        let tick_period = Duration::from_nanos(NANOS_PER_SEC / self.tick_hz as u64);
        let dt_s = 1.0_f32 / self.tick_hz as f32;

        let stream = async_stream::stream! {
            let mut interval = tokio::time::interval(tick_period);
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            let mut state = SimState::new();
            let mut t: f32 = 0.0;

            loop {
                tokio::select! {
                    biased;
                    _ = cancel.cancelled() => {
                        tracing::debug!("sim adapter cancelled");
                        break;
                    }
                    _ = interval.tick() => {
                        let frame = build_frame(&mut state, t, dt_s);
                        yield Ok(frame);
                        t += dt_s;
                    }
                }
            }
        };
        Ok(Box::pin(stream))
    }
}

fn build_frame(state: &mut SimState, t: f32, dt_s: f32) -> TelemetryFrame {
    let timestamp_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);

    let speed_mps = (40.0 + 30.0 * (t * 0.3).sin()).clamp(0.0, 80.0);

    state.gear = state.gear.clamp(1, GEAR_RATIOS.len() as i8);
    let ratio = GEAR_RATIOS[(state.gear - 1) as usize];
    let target_rpm = (speed_mps * 60.0 * ratio).clamp(IDLE_RPM, MAX_RPM);
    let rpm = state.current_rpm + (target_rpm - state.current_rpm) * RPM_SMOOTHING;
    state.current_rpm = rpm;

    if rpm > 0.85 * MAX_RPM && state.gear < GEAR_RATIOS.len() as i8 {
        state.gear += 1;
    } else if rpm < 0.35 * MAX_RPM && state.gear > 1 {
        state.gear -= 1;
    }

    let throttle = (0.6 + 0.4 * (t * 1.1).sin()).clamp(0.0, 1.0);
    let brake = (0.2 * (t * 0.7 + 1.0).sin().max(0.0)).clamp(0.0, 1.0);
    let clutch = 0.0_f32;
    let steering = 0.4 * (t * 0.5).sin();

    let motion = Motion {
        accel_x: Some(0.5 * (t * 0.4).sin()),
        accel_y: Some(0.3 * (t * 0.6).cos()),
        accel_z: Some(9.81),
        vel_x: Some(speed_mps),
        vel_y: Some(0.2 * (t * 0.5).sin()),
        vel_z: Some(0.0),
        yaw: Some(steering * 0.5),
        pitch: Some(0.02 * (t * 0.3).sin()),
        roll: Some(0.03 * (t * 0.4).cos()),
    };

    let wheel_speed_rps = speed_mps / WHEEL_RADIUS_M;
    let make_wheel = |slip_bias: f32, temp_bias: f32| WheelState {
        speed_rps: Some(wheel_speed_rps),
        slip_ratio: Some(0.02 * (t * 0.9 + slip_bias).sin()),
        surface_temp_c: Some(80.0 + temp_bias + 2.0 * (t * 0.2).sin()),
        brake_temp_c: Some(120.0 + temp_bias + 5.0 * brake),
        tire_pressure_kpa: Some(200.0),
    };
    let wheels = Wheels {
        fl: Some(make_wheel(0.0, 0.0)),
        fr: Some(make_wheel(0.5, 0.5)),
        rl: Some(make_wheel(1.0, -0.5)),
        rr: Some(make_wheel(1.5, -1.0)),
    };

    state.path_param += speed_mps * dt_s;
    if state.path_param >= TRACK_LENGTH_M {
        state.path_param -= TRACK_LENGTH_M;
    }
    let theta = (state.path_param / TRACK_LENGTH_M) * std::f32::consts::TAU;
    let position = Position {
        x: TRACK_X_AMPLITUDE_M * (2.0 * theta).sin(),
        y: 0.0,
        z: TRACK_Z_AMPLITUDE_M * (3.0 * theta + TRACK_Z_PHASE).sin(),
    };

    let drain_l_per_s =
        throttle * FUEL_THROTTLE_DRAIN_L_PER_S + (rpm / MAX_RPM) * FUEL_RPM_DRAIN_L_PER_S;
    state.fuel_fraction = (state.fuel_fraction - (drain_l_per_s / FUEL_CAPACITY_L) * dt_s).max(0.0);
    let fuel = Fuel {
        fraction: state.fuel_fraction,
        capacity_l: Some(FUEL_CAPACITY_L),
        used_l: Some(FUEL_CAPACITY_L * (1.0 - state.fuel_fraction)),
    };

    let mut lap_time_ms = ((t - state.lap_start_s) * 1000.0).max(0.0) as u32;
    if lap_time_ms >= (LAP_DURATION_S * 1000.0) as u32 {
        let completed = lap_time_ms;
        state.best_lap_ms = Some(match state.best_lap_ms {
            Some(prev) => prev.min(completed),
            None => completed,
        });
        state.last_lap_ms = Some(completed);
        state.last_lap_emit_until = Some(timestamp_ms + LAST_LAP_EMIT_WINDOW_MS);
        state.lap += 1;
        state.lap_start_s = t;
        lap_time_ms = 0;
    }

    if let Some(until) = state.last_lap_emit_until {
        if timestamp_ms > until {
            state.last_lap_ms = None;
            state.last_lap_emit_until = None;
        }
    }

    let session = Session {
        lap: Some(state.lap),
        lap_time_ms: Some(lap_time_ms),
        best_lap_ms: state.best_lap_ms,
        last_lap_ms: state.last_lap_ms,
        position: Some(1),
    };

    TelemetryFrame {
        source: SimAdapter::SOURCE_ID.to_string(),
        timestamp_ms,
        slip_convention: SlipConvention::Sim,
        speed_mps: Some(speed_mps),
        rpm: Some(rpm),
        max_rpm: Some(MAX_RPM),
        gear: Some(state.gear),
        throttle: Some(throttle),
        brake: Some(brake),
        clutch: Some(clutch),
        steering: Some(steering),
        rev_lights_percent: None,
        rev_lights_bit_value: None,
        suggested_gear: None,
        motion: Some(motion),
        wheels: Some(wheels),
        session: Some(session),
        position: Some(position),
        fuel: Some(fuel),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::StreamExt;

    const TEST_TICK_HZ: f32 = 60.0;
    const STREAM_TEST_TICK_HZ: u32 = 1000;
    const STREAM_TEST_DEADLINE: Duration = Duration::from_secs(2);

    #[test]
    fn build_frame_keeps_gear_within_ratio_table() {
        let mut state = SimState::new();
        let dt = 1.0 / TEST_TICK_HZ;
        let mut t = 0.0_f32;
        for _ in 0..600 {
            let frame = build_frame(&mut state, t, dt);
            assert_eq!(frame.slip_convention, SlipConvention::Sim);
            assert!(
                state.gear >= 1 && state.gear <= GEAR_RATIOS.len() as i8,
                "gear out of range: {}",
                state.gear
            );
            t += dt;
        }
    }

    #[test]
    fn build_frame_drains_fuel_monotonically_under_throttle() {
        let mut state = SimState::new();
        let dt = 1.0 / TEST_TICK_HZ;
        let mut prev = 1.0_f32;
        let mut t = 0.0_f32;
        for _ in 0..600 {
            let frame = build_frame(&mut state, t, dt);
            let f = frame.fuel.as_ref().expect("fuel").fraction;
            assert!(f <= prev + 1e-6, "fuel rose from {} to {}", prev, f);
            prev = f;
            t += dt;
        }
        assert!(prev < 1.0, "fuel did not drain over 10s, got {}", prev);
    }

    #[test]
    fn build_frame_rolls_over_lap_and_publishes_last_lap_ms() {
        let mut state = SimState::new();
        let dt = 0.1_f32;
        let mut t = 0.0_f32;
        let mut last_lap_at_rollover: Option<u32> = None;
        for _ in 0..((LAP_DURATION_S as i32 + 10) * 10) {
            let frame = build_frame(&mut state, t, dt);
            let session = frame.session.as_ref().expect("session");
            if session.lap == Some(2) && last_lap_at_rollover.is_none() {
                last_lap_at_rollover = session.last_lap_ms;
                break;
            }
            t += dt;
        }
        let last = last_lap_at_rollover.expect("lap did not roll over");
        assert!(
            last >= (LAP_DURATION_S * 1000.0) as u32,
            "lastLapMs {} below LAP_DURATION_S",
            last
        );
    }

    #[test]
    fn build_frame_position_stays_within_track_envelope() {
        let mut state = SimState::new();
        let dt = 1.0 / TEST_TICK_HZ;
        let mut t = 0.0_f32;
        for _ in 0..600 {
            let frame = build_frame(&mut state, t, dt);
            let p = frame.position.as_ref().expect("position");
            assert!(p.x.abs() <= TRACK_X_AMPLITUDE_M + 1e-3);
            assert!(p.z.abs() <= TRACK_Z_AMPLITUDE_M + 1e-3);
            assert_eq!(p.y, 0.0);
            t += dt;
        }
    }

    #[tokio::test]
    async fn stream_yields_frames_until_cancel_then_terminates() {
        let mut adapter = SimAdapter::new(STREAM_TEST_TICK_HZ);
        let cancel = CancellationToken::new();
        let mut stream = adapter.start(cancel.clone()).await.expect("start");

        for _ in 0..3 {
            let next = tokio::time::timeout(STREAM_TEST_DEADLINE, stream.next())
                .await
                .expect("frame deadline")
                .expect("stream ended early")
                .expect("adapter error");
            assert_eq!(next.slip_convention, SlipConvention::Sim);
            assert_eq!(next.source, SimAdapter::SOURCE_ID);
        }

        cancel.cancel();
        let tail = tokio::time::timeout(STREAM_TEST_DEADLINE, async {
            while stream.next().await.is_some() {}
        })
        .await;
        assert!(tail.is_ok(), "stream did not terminate after cancel");
    }
}
