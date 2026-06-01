use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::{SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use telemetry_core::{
    AdapterError, FrameStream, Fuel, Motion, Position, Session, SlipConvention, TelemetryAdapter,
    TelemetryFrame, WheelState, Wheels,
};
use tokio::net::UdpSocket;
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;
use tokio_util::sync::CancellationToken;

use crate::parser::{hex_preview, parse_fh6, Fh6FrameFields};
use crate::source::{PacketSource, UdpPacketSource};
use crate::SOURCE_ID;

/// Outbound channel depth. FH6 emits at up to ~60 Hz; the pump consumer
/// drains continuously. 64 is ~1 s of headroom, enough to absorb a scheduler
/// hiccup without dropping frames. Matches the F1 25 crate.
const FRAME_CHANNEL_DEPTH: usize = 64;

/// Max UDP datagram size we accept. FH6 datagrams are 324 B; 2048 leaves
/// safety room for any future Forza layout growth without truncation.
const MAX_DATAGRAM_BYTES: usize = 2048;

/// Hex preview cap for the raw-bytes logging path. Sized to the full FH6
/// packet length so field-offset bugs can be localized from the captured
/// hex line alone - a truncated preview hides exactly the dash-extension
/// bytes (>= offset 232) where the suspected misalignment lives. Kept
/// pinned to `FH6_PACKET_LEN` so the preview can never go stale relative
/// to the parser's accepted size.
const TRACE_HEX_PREVIEW_BYTES: usize = crate::parser::FH6_PACKET_LEN;

/// Pedal inputs (`accel`, `brake`, `clutch`) arrive as `u8` 0..=255; divide
/// to normalise into the 0..=1 contract the frame uses for every adapter.
const PEDAL_DIVISOR: f32 = 255.0;

/// Steering arrives as `i8` -127..=127; divide to normalise into the
/// -1.0..=1.0 contract the frame uses for every adapter. 127.0 (not 128.0)
/// because both extremes are symmetric in the `i8` range Forza emits.
const STEER_DIVISOR: f32 = 127.0;

/// FH6 exposes neither rev-lights nor a suggested-gear field, so the shift
/// overlay's cues are synthesised here from rpm/max_rpm/gear/throttle. Tuned
/// so the upshift hint fires only when the driver is committed (high throttle,
/// near redline) in a forward gear - avoiding nag during lift-off, downshifts,
/// neutral, or reverse. Hoisted to module scope so the thresholds are visible
/// to anyone reading the projection.
///
/// Forza's `max_rpm` is the hard limiter, not the start of the red zone, and
/// many cars' power curves fall off well before it. Firing the full-bar
/// "shift now" cue at 90% leaves roughly one upshift-reaction window of
/// anticipation and matches sim-dash convention of full-bar blue shy of the
/// limiter, while staying conservative enough not to nag mid-power-band. The
/// overlay's 15-LED progressive fill still handles the lead-up via
/// `rev_lights_percent`; this threshold only gates the bar-wide flash.
const SHIFT_RPM_FRACTION: f32 = 0.90;
const SHIFT_THROTTLE_GATE: f32 = 0.4;
/// Forza's gearbox tops out at 10 forward gears; no advice once the player is
/// already in the top gear.
const MAX_FORWARD_GEAR: i8 = 10;

pub struct Fh6Adapter {
    port: u16,
    log_packets: bool,
}

impl Fh6Adapter {
    pub fn new(port: u16) -> Self {
        Self {
            port,
            log_packets: false,
        }
    }

    pub fn with_log_packets(mut self, log_packets: bool) -> Self {
        self.log_packets = log_packets;
        self
    }
}

#[async_trait]
impl TelemetryAdapter for Fh6Adapter {
    async fn start(&mut self, cancel: CancellationToken) -> Result<FrameStream, AdapterError> {
        let addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), self.port);
        let socket = UdpSocket::bind(addr)
            .await
            .map_err(|e| AdapterError::Unavailable(format!("bind {addr}: {e}")))?;
        tracing::info!(port = self.port, "FH6 adapter bound");

        let source = UdpPacketSource::new(socket);
        Ok(spawn_loop(
            Box::new(source),
            cancel,
            self.port,
            self.log_packets,
        ))
    }
}

fn spawn_loop(
    mut source: Box<dyn PacketSource>,
    cancel: CancellationToken,
    port: u16,
    log_packets: bool,
) -> FrameStream {
    let (tx, rx) = mpsc::channel::<Result<TelemetryFrame, AdapterError>>(FRAME_CHANNEL_DEPTH);
    tokio::spawn(async move {
        let mut buf = vec![0u8; MAX_DATAGRAM_BYTES];
        let mut announced_first = false;
        loop {
            tokio::select! {
                biased;
                _ = cancel.cancelled() => {
                    tracing::debug!(port, "FH6 adapter cancelled");
                    break;
                }
                recv = source.recv(&mut buf) => {
                    match recv {
                        Ok(len) => {
                            if !announced_first {
                                tracing::info!(port, "first FH6 packet received");
                                announced_first = true;
                            }
                            let out = handle_datagram(&buf[..len], log_packets);
                            if tx.send(out).await.is_err() {
                                break;
                            }
                        }
                        Err(e) => {
                            tracing::warn!(port, error = %e, "FH6 recv error");
                            // Surface as IO error so the pump logs once but
                            // keeps the stream alive; a truly fatal socket
                            // condition will repeat and self-evidence.
                            if tx.send(Err(AdapterError::Io(e))).await.is_err() {
                                break;
                            }
                        }
                    }
                }
            }
        }
    });
    Box::pin(ReceiverStream::new(rx))
}

/// FH6 has a single packet type so every datagram either projects a frame or
/// reports a parse error; there is no state to accumulate across datagrams.
fn handle_datagram(bytes: &[u8], log_packets: bool) -> Result<TelemetryFrame, AdapterError> {
    tracing::debug!(len = bytes.len(), "fh6 datagram");
    // `log_packets` is a user-facing setting; raise the raw-bytes event to
    // `info` so it surfaces under the app's default `EnvFilter`. The trace
    // branch stays as a dev-only escape hatch via `RUST_LOG=...=trace`.
    if log_packets {
        let cap = bytes.len().min(TRACE_HEX_PREVIEW_BYTES);
        tracing::info!(hex = %hex_preview(&bytes[..cap]), "fh6 raw");
    } else if tracing::enabled!(tracing::Level::TRACE) {
        let cap = bytes.len().min(TRACE_HEX_PREVIEW_BYTES);
        tracing::trace!(hex = %hex_preview(&bytes[..cap]), "fh6 raw");
    }
    parse_fh6(bytes).map(project_frame)
}

fn project_frame(p: Fh6FrameFields) -> TelemetryFrame {
    // `SystemTime::now()` over the FH6 `TimestampMS` field because the FH6
    // timestamp is a 32-bit ms counter that wraps at ~49.7 days; wall-clock
    // ms keeps cross-source ordering honest and matches the F1 25 adapter.
    let timestamp_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);

    let wheels = Wheels {
        fl: Some(wheel_state(p.wheels.slip_ratio[0], p.wheels.tire_temp_f[0])),
        fr: Some(wheel_state(p.wheels.slip_ratio[1], p.wheels.tire_temp_f[1])),
        rl: Some(wheel_state(p.wheels.slip_ratio[2], p.wheels.tire_temp_f[2])),
        rr: Some(wheel_state(p.wheels.slip_ratio[3], p.wheels.tire_temp_f[3])),
    };

    let motion = Motion {
        accel_x: Some(p.motion.accel_x_mps2),
        accel_y: Some(p.motion.accel_y_mps2),
        accel_z: Some(p.motion.accel_z_mps2),
        vel_x: Some(p.motion.vel_x),
        vel_y: Some(p.motion.vel_y),
        vel_z: Some(p.motion.vel_z),
        yaw: Some(p.motion.yaw),
        pitch: Some(p.motion.pitch),
        roll: Some(p.motion.roll),
    };

    let position = Position {
        x: p.motion.world_x,
        y: p.motion.world_y,
        z: p.motion.world_z,
    };

    let session = Session {
        // FH6 numbers laps from 0; surface a 1-indexed value so UI labels and
        // F1 lap numbers align.
        lap: Some(u32::from(p.lap.lap_number_zero_indexed) + 1),
        lap_time_ms: Some(seconds_to_ms(p.lap.current_lap_s)),
        best_lap_ms: (p.lap.best_lap_s > 0.0).then_some(seconds_to_ms(p.lap.best_lap_s)),
        // 0 s is the sentinel for "no completed lap yet"; drop it so the UI
        // does not flash 00:00 between session start and first crossing.
        last_lap_ms: (p.lap.last_lap_s > 0.0).then_some(seconds_to_ms(p.lap.last_lap_s)),
        position: Some(p.lap.race_position),
    };

    // FH6 exposes a normalised tank fraction but not capacity in litres; the
    // None slots are honest about the absence rather than fabricating a value.
    let fuel = Fuel {
        fraction: p.car.fuel_fraction.clamp(0.0, 1.0),
        capacity_l: None,
        used_l: None,
    };

    // FH6 has no per-team LED bitfield, so the overlay drives 15 LEDs from
    // this scalar via its threshold table. `max_rpm == 0` is the menu /
    // pre-race sentinel (see `max_rpm` projection below); guard against it
    // both to avoid divide-by-zero and to keep the percent honest.
    let throttle = f32::from(p.car.accel_u8) / PEDAL_DIVISOR;
    let rev_lights_percent = (p.car.max_rpm > 0.0)
        .then(|| (p.car.engine_rpm / p.car.max_rpm * 100.0).clamp(0.0, 100.0) as u8);
    let suggested_gear = (p.car.max_rpm > 0.0
        && p.car.gear >= 1
        && p.car.gear < MAX_FORWARD_GEAR
        && throttle > SHIFT_THROTTLE_GATE
        && p.car.engine_rpm / p.car.max_rpm >= SHIFT_RPM_FRACTION)
        .then(|| p.car.gear + 1);

    TelemetryFrame {
        source: SOURCE_ID.to_string(),
        timestamp_ms,
        slip_convention: SlipConvention::ForzaNormalized,
        speed_mps: Some(p.car.speed_mps),
        rpm: Some(p.car.engine_rpm),
        // FH6 emits 0 for EngineMaxRpm in menu/pre-race frames; the sentinel
        // guard keeps the rev-limiter UI honest until the source publishes a
        // real ceiling.
        max_rpm: (p.car.max_rpm > 0.0).then_some(p.car.max_rpm),
        gear: Some(p.car.gear),
        throttle: Some(throttle),
        brake: Some(f32::from(p.car.brake_u8) / PEDAL_DIVISOR),
        clutch: Some(f32::from(p.car.clutch_u8) / PEDAL_DIVISOR),
        steering: Some(f32::from(p.car.steer_i8) / STEER_DIVISOR),
        rev_lights_bit_value: None,
        rev_lights_percent,
        suggested_gear,
        motion: Some(motion),
        wheels: Some(wheels),
        session: Some(session),
        position: Some(position),
        fuel: Some(fuel),
    }
}

fn wheel_state(slip_ratio: f32, tire_temp_f: f32) -> WheelState {
    WheelState {
        speed_rps: None,
        // Forza-normalised slip; tagged at the frame level via
        // `SlipConvention::ForzaNormalized` so consumers cannot conflate it
        // with SAE slip from F1.
        slip_ratio: Some(slip_ratio),
        surface_temp_c: Some(f_to_c(tire_temp_f)),
        brake_temp_c: None,
        tire_pressure_kpa: None,
    }
}

#[inline]
fn f_to_c(f: f32) -> f32 {
    (f - 32.0) * 5.0 / 9.0
}

#[inline]
fn seconds_to_ms(s: f32) -> u32 {
    (s.max(0.0) * 1000.0).round() as u32
}

#[cfg(test)]
mod tests {
    use futures::StreamExt;

    use super::*;
    use crate::parser::FH6_PACKET_LEN;
    use crate::source::VecPacketSource;

    /// Build a minimal but plausible FH6 buffer with the fields the projection
    /// reads at their documented offsets. Mirrors the parser's offset table.
    fn fh6_packet() -> Vec<u8> {
        let mut b = vec![0u8; FH6_PACKET_LEN];
        // EngineMaxRpm @ 8
        b[8..12].copy_from_slice(&15000.0f32.to_le_bytes());
        // EngineRpm @ 16
        b[16..20].copy_from_slice(&7200.0f32.to_le_bytes());
        // AccelerationX/Y/Z @ 20/24/28
        b[20..24].copy_from_slice(&1.0f32.to_le_bytes());
        b[24..28].copy_from_slice(&9.8f32.to_le_bytes());
        b[28..32].copy_from_slice(&(-2.0f32).to_le_bytes());
        // Slip FL/FR/RL/RR @ 84/88/92/96
        b[84..88].copy_from_slice(&0.10f32.to_le_bytes());
        b[88..92].copy_from_slice(&0.20f32.to_le_bytes());
        b[92..96].copy_from_slice(&0.30f32.to_le_bytes());
        b[96..100].copy_from_slice(&0.40f32.to_le_bytes());
        // FH6 dash offsets are FH5 + 12 (12-byte CarGroup/Smashable insert).
        // Position @ 244/248/252
        b[244..248].copy_from_slice(&100.0f32.to_le_bytes());
        b[248..252].copy_from_slice(&2.0f32.to_le_bytes());
        b[252..256].copy_from_slice(&(-50.0f32).to_le_bytes());
        // Speed @ 256
        b[256..260].copy_from_slice(&60.0f32.to_le_bytes());
        // Tire temp F: 212/194/176/32 -> 100/90/80/0 °C
        b[268..272].copy_from_slice(&212.0f32.to_le_bytes());
        b[272..276].copy_from_slice(&194.0f32.to_le_bytes());
        b[276..280].copy_from_slice(&176.0f32.to_le_bytes());
        b[280..284].copy_from_slice(&32.0f32.to_le_bytes());
        // Fuel fraction @ 288
        b[288..292].copy_from_slice(&0.75f32.to_le_bytes());
        // BestLap/LastLap/CurrentLap @ 296/300/304
        b[296..300].copy_from_slice(&72.0f32.to_le_bytes());
        b[300..304].copy_from_slice(&75.5f32.to_le_bytes());
        b[304..308].copy_from_slice(&12.25f32.to_le_bytes());
        // Lap number (u16) @ 312, race pos @ 314
        b[312..314].copy_from_slice(&2u16.to_le_bytes());
        b[314] = 7;
        // Pedals @ 315/316/317
        b[315] = 255;
        b[316] = 0;
        b[317] = 128;
        // Gear @ 319 (signed -1 for reverse round-trip)
        b[319] = (-1i8) as u8;
        // Steer @ 320 (signed)
        b[320] = (-64i8) as u8;
        b
    }

    #[test]
    fn project_frame_normalises_units_and_carries_forza_slip_tag() {
        let parsed = parse_fh6(&fh6_packet()).unwrap();
        let frame = project_frame(parsed);

        assert_eq!(frame.source, SOURCE_ID);
        assert_eq!(frame.slip_convention, SlipConvention::ForzaNormalized);
        assert_eq!(frame.speed_mps, Some(60.0));
        assert_eq!(frame.rpm, Some(7200.0));
        assert_eq!(frame.max_rpm, Some(15000.0));
        assert_eq!(frame.gear, Some(-1));
        assert!((frame.throttle.unwrap() - 1.0).abs() < 1e-6);
        assert_eq!(frame.brake, Some(0.0));
        assert!((frame.clutch.unwrap() - 128.0 / 255.0).abs() < 1e-6);
        assert!((frame.steering.unwrap() - (-64.0 / 127.0)).abs() < 1e-6);

        let w = frame.wheels.unwrap();
        let fl = w.fl.unwrap();
        let rr = w.rr.unwrap();
        assert_eq!(fl.slip_ratio, Some(0.10));
        assert_eq!(w.fr.unwrap().slip_ratio, Some(0.20));
        assert_eq!(w.rl.unwrap().slip_ratio, Some(0.30));
        assert_eq!(rr.slip_ratio, Some(0.40));
        assert!((fl.surface_temp_c.unwrap() - 100.0).abs() < 1e-3);
        assert!((rr.surface_temp_c.unwrap() - 0.0).abs() < 1e-3);
        assert_eq!(fl.brake_temp_c, None);
        assert_eq!(fl.tire_pressure_kpa, None);

        let m = frame.motion.unwrap();
        assert_eq!(m.accel_x, Some(1.0));
        assert_eq!(m.accel_y, Some(9.8));
        assert_eq!(m.accel_z, Some(-2.0));

        let p = frame.position.unwrap();
        assert_eq!((p.x, p.y, p.z), (100.0, 2.0, -50.0));

        let s = frame.session.unwrap();
        assert_eq!(s.lap, Some(3), "FH6 lap 2 must surface as 1-indexed 3");
        assert_eq!(s.lap_time_ms, Some(12_250));
        assert_eq!(s.last_lap_ms, Some(75_500));
        assert_eq!(s.best_lap_ms, Some(72_000));
        assert_eq!(s.position, Some(7));

        let fuel = frame.fuel.unwrap();
        assert!((fuel.fraction - 0.75).abs() < 1e-6);
        assert_eq!(fuel.capacity_l, None);
        assert_eq!(fuel.used_l, None);
    }

    #[test]
    fn project_frame_drops_zero_lap_sentinels() {
        let mut bytes = vec![0u8; FH6_PACKET_LEN];
        // Force last and best to zero, current to a small positive value.
        bytes[304..308].copy_from_slice(&1.0f32.to_le_bytes());
        let parsed = parse_fh6(&bytes).unwrap();
        let frame = project_frame(parsed);
        let s = frame.session.unwrap();
        assert_eq!(s.last_lap_ms, None);
        assert_eq!(s.best_lap_ms, None);
        assert_eq!(s.lap_time_ms, Some(1_000));
    }

    /// Build a packet with the four inputs the shift-light heuristic reads.
    /// All other fields stay zero - the heuristic must not depend on them.
    fn shift_packet(rpm: f32, max_rpm: f32, gear: i8, throttle_u8: u8) -> Vec<u8> {
        let mut b = vec![0u8; FH6_PACKET_LEN];
        b[8..12].copy_from_slice(&max_rpm.to_le_bytes());
        b[16..20].copy_from_slice(&rpm.to_le_bytes());
        b[315] = throttle_u8;
        b[319] = gear as u8;
        b
    }

    #[test]
    fn project_frame_emits_suggested_gear_above_threshold() {
        // 96% of redline in 3rd at >40% throttle -> recommend 4th, lights at 96%.
        let bytes = shift_packet(9600.0, 10000.0, 3, (0.6 * PEDAL_DIVISOR) as u8);
        let frame = project_frame(parse_fh6(&bytes).unwrap());
        assert_eq!(frame.suggested_gear, Some(4));
        assert_eq!(frame.rev_lights_percent, Some(96));
    }

    #[test]
    fn project_frame_suppresses_suggested_gear_below_threshold() {
        // 85% of redline is below the 90% gate; the percent ramp still reports.
        let bytes = shift_packet(8500.0, 10000.0, 3, (0.6 * PEDAL_DIVISOR) as u8);
        let frame = project_frame(parse_fh6(&bytes).unwrap());
        assert_eq!(frame.suggested_gear, None);
        assert_eq!(frame.rev_lights_percent, Some(85));
    }

    #[test]
    fn project_frame_suppresses_suggested_gear_off_throttle() {
        // 97% of redline but throttle below the 0.4 gate -> driver is lifting,
        // not committing; no upshift nag.
        let bytes = shift_packet(9700.0, 10000.0, 3, (0.2 * PEDAL_DIVISOR) as u8);
        let frame = project_frame(parse_fh6(&bytes).unwrap());
        assert_eq!(frame.suggested_gear, None);
    }

    #[test]
    fn project_frame_suppresses_suggested_gear_in_neutral_or_reverse() {
        // Hard floor at gear >= 1: never advise out of neutral or reverse.
        for gear in [-1i8, 0] {
            let bytes = shift_packet(9700.0, 10000.0, gear, (0.6 * PEDAL_DIVISOR) as u8);
            let frame = project_frame(parse_fh6(&bytes).unwrap());
            assert_eq!(
                frame.suggested_gear, None,
                "gear {gear} must not produce an upshift suggestion"
            );
        }
    }

    #[test]
    fn project_frame_drops_zero_max_rpm_sentinel() {
        // Menu / pre-race frame: EngineMaxRpm=0 must surface as `None` so the
        // rev-limiter UI does not divide by zero or render a 0-ceiling bar.
        let zero_bytes = vec![0u8; FH6_PACKET_LEN];
        let zero_frame = project_frame(parse_fh6(&zero_bytes).unwrap());
        assert_eq!(zero_frame.max_rpm, None);

        let mut active_bytes = vec![0u8; FH6_PACKET_LEN];
        active_bytes[8..12].copy_from_slice(&15000.0f32.to_le_bytes());
        let active_frame = project_frame(parse_fh6(&active_bytes).unwrap());
        assert_eq!(active_frame.max_rpm, Some(15000.0));
    }

    #[test]
    fn handle_datagram_rejects_wrong_length_with_parse_error() {
        let short = vec![0u8; FH6_PACKET_LEN - 1];
        let err = handle_datagram(&short, false).unwrap_err();
        assert!(matches!(err, AdapterError::Parse(_)));
    }

    #[tokio::test]
    async fn loop_yields_frames_from_scripted_source_and_exits_on_cancel() {
        let packets = vec![fh6_packet(), fh6_packet()];
        let source = VecPacketSource::new(packets);
        let cancel = CancellationToken::new();
        let mut stream = spawn_loop(Box::new(source), cancel.clone(), 5300, false);

        let f1 = stream.next().await.expect("frame1").expect("ok");
        let f2 = stream.next().await.expect("frame2").expect("ok");
        assert_eq!(f1.source, SOURCE_ID);
        assert_eq!(f2.source, SOURCE_ID);
        assert_eq!(f1.slip_convention, SlipConvention::ForzaNormalized);

        cancel.cancel();
        let tail = tokio::time::timeout(std::time::Duration::from_secs(2), async {
            while stream.next().await.is_some() {}
        })
        .await;
        assert!(tail.is_ok(), "stream did not terminate after cancel");
    }

    #[tokio::test]
    async fn malformed_packet_surfaces_parse_error_then_loop_continues() {
        let packets = vec![vec![0u8; 4], fh6_packet()];
        let source = VecPacketSource::new(packets);
        let cancel = CancellationToken::new();
        let mut stream = spawn_loop(Box::new(source), cancel.clone(), 5300, false);

        let first = stream.next().await.expect("first item");
        assert!(matches!(first, Err(AdapterError::Parse(_))));

        let second = stream.next().await.expect("second item");
        assert!(second.is_ok(), "loop must keep going after parse error");

        cancel.cancel();
    }

    /// Mirrors the app's default `EnvFilter` in `src-tauri/src/main.rs`.
    /// Drift risk acknowledged: if that string changes, this constant must
    /// follow so the regression keeps pinning real-world visibility.
    const APP_DEFAULT_FILTER: &str =
        "info,ultimate_telemetry=debug,telemetry_f1_25=debug,telemetry_fh6=debug";

    #[derive(Clone)]
    struct VecWriter(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);

    impl std::io::Write for VecWriter {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for VecWriter {
        type Writer = VecWriter;
        fn make_writer(&'a self) -> Self::Writer {
            self.clone()
        }
    }

    fn capture_handle_datagram(log_packets: bool) -> String {
        let buf = std::sync::Arc::new(std::sync::Mutex::new(Vec::<u8>::new()));
        let writer = VecWriter(buf.clone());
        let subscriber = tracing_subscriber::fmt()
            .with_env_filter(tracing_subscriber::EnvFilter::new(APP_DEFAULT_FILTER))
            .with_writer(writer)
            .with_ansi(false)
            .finish();
        tracing::subscriber::with_default(subscriber, || {
            let _ = handle_datagram(&fh6_packet(), log_packets);
        });
        let bytes = buf.lock().unwrap().clone();
        String::from_utf8(bytes).unwrap()
    }

    #[test]
    fn log_packets_true_emits_raw_event_under_default_filter() {
        let captured = capture_handle_datagram(true);
        assert!(
            captured.contains("fh6 raw"),
            "log_packets=true must surface the raw-bytes event under the app's default filter; captured: {captured}"
        );
    }

    #[test]
    fn log_packets_false_suppresses_raw_event_under_default_filter() {
        let captured = capture_handle_datagram(false);
        assert!(
            !captured.contains("fh6 raw"),
            "log_packets=false must not emit the raw-bytes event at info/debug; captured: {captured}"
        );
    }

    #[test]
    fn f_to_c_matches_known_points() {
        assert!((f_to_c(32.0) - 0.0).abs() < 1e-3);
        assert!((f_to_c(212.0) - 100.0).abs() < 1e-3);
        assert!((f_to_c(-40.0) - (-40.0)).abs() < 1e-3);
    }
}
