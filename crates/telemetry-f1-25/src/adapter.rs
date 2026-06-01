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

use crate::parser::{
    hex_preview, parse_car_status, parse_car_telemetry, parse_header, parse_lap_data, parse_motion,
    parse_suggested_gear, reorder_wheels, CarStatusFields, CarTelemetryFields, LapDataFields,
    MotionFields, F1_FUEL_DENSITY_KG_PER_L, G_TO_MPS2, PACKET_ID_CAR_STATUS,
    PACKET_ID_CAR_TELEMETRY, PACKET_ID_LAP_DATA, PACKET_ID_MOTION, PACKET_ID_SESSION,
};
use crate::source::{PacketSource, UdpPacketSource};
use crate::SOURCE_ID;

/// Outbound channel depth. F1 25 emits at most 60 Hz; the pump consumer drains
/// continuously. 64 is two seconds of headroom, more than enough to absorb a
/// scheduler hiccup without dropping frames.
const FRAME_CHANNEL_DEPTH: usize = 64;

/// Max UDP datagram size we accept. F1 25 datagrams cap at ~1460 B (CarMotion
/// with 22 cars is the largest). 2048 leaves room for any future growth
/// without truncation.
const MAX_DATAGRAM_BYTES: usize = 2048;

/// Hex preview cap for `trace!` logging. 64 B is enough to see the header and
/// the first few car-record bytes without flooding the log.
const TRACE_HEX_PREVIEW_BYTES: usize = 64;

const KPH_TO_MPS: f32 = 1000.0 / 3600.0;

pub struct F125Adapter {
    port: u16,
    log_packets: bool,
}

impl F125Adapter {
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
impl TelemetryAdapter for F125Adapter {
    async fn start(&mut self, cancel: CancellationToken) -> Result<FrameStream, AdapterError> {
        let addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), self.port);
        let socket = UdpSocket::bind(addr)
            .await
            .map_err(|e| AdapterError::Unavailable(format!("bind {addr}: {e}")))?;
        tracing::info!(port = self.port, "F1 25 adapter bound");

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
        let mut state = F125State::default();
        let mut announced_first = false;
        loop {
            tokio::select! {
                biased;
                _ = cancel.cancelled() => {
                    tracing::debug!(port, "F1 25 adapter cancelled");
                    break;
                }
                recv = source.recv(&mut buf) => {
                    match recv {
                        Ok(len) => {
                            if !announced_first {
                                tracing::info!(port, "first F1 25 packet received");
                                announced_first = true;
                            }
                            if let Some(out) = handle_datagram(&buf[..len], &mut state, log_packets) {
                                if tx.send(out).await.is_err() {
                                    break;
                                }
                            }
                        }
                        Err(e) => {
                            tracing::warn!(port, error = %e, "F1 25 recv error");
                            // Surface as transient parse-style error so the
                            // pump logs once but keeps the stream alive; a
                            // truly fatal socket condition will repeat and
                            // self-evidence in the logs.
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

/// Returns `Some(frame)` only for packets that synthesize a `TelemetryFrame`
/// (Car Telemetry is the cadence driver). Other packets update `state` and
/// return `None`; malformed packets return `Some(Err(_))` so the pump logs a
/// single warn without tearing down the stream.
fn handle_datagram(
    bytes: &[u8],
    state: &mut F125State,
    log_packets: bool,
) -> Option<Result<TelemetryFrame, AdapterError>> {
    let header = match parse_header(bytes) {
        Ok(h) => h,
        Err(e) => return Some(Err(e)),
    };
    tracing::debug!(
        len = bytes.len(),
        packet_id = header.packet_id,
        "f1_25 datagram"
    );
    // `log_packets` is a user-facing setting; raise the raw-bytes event to
    // `info` so it surfaces under the app's default `EnvFilter`. The trace
    // branch stays as a dev-only escape hatch via `RUST_LOG=...=trace`.
    if log_packets {
        let cap = bytes.len().min(TRACE_HEX_PREVIEW_BYTES);
        tracing::info!(packet_id = header.packet_id, hex = %hex_preview(&bytes[..cap]), "f1_25 raw");
    } else if tracing::enabled!(tracing::Level::TRACE) {
        let cap = bytes.len().min(TRACE_HEX_PREVIEW_BYTES);
        tracing::trace!(packet_id = header.packet_id, hex = %hex_preview(&bytes[..cap]), "f1_25 raw");
    }

    match header.packet_id {
        PACKET_ID_MOTION => match parse_motion(bytes, &header) {
            Ok(m) => {
                state.motion = Some(m);
                None
            }
            Err(e) => Some(Err(e)),
        },
        PACKET_ID_SESSION => {
            tracing::trace!("f1_25 session packet (no fields projected)");
            None
        }
        PACKET_ID_LAP_DATA => match parse_lap_data(bytes, &header) {
            Ok(l) => {
                state.lap = Some(l);
                None
            }
            Err(e) => Some(Err(e)),
        },
        PACKET_ID_CAR_STATUS => match parse_car_status(bytes, &header) {
            Ok(s) => {
                state.status = Some(s);
                None
            }
            Err(e) => Some(Err(e)),
        },
        PACKET_ID_CAR_TELEMETRY => match parse_car_telemetry(bytes, &header) {
            Ok(t) => {
                let suggested_gear = parse_suggested_gear(bytes);
                Some(Ok(project_frame(&t, state, suggested_gear)))
            }
            Err(e) => Some(Err(e)),
        },
        _ => None,
    }
}

#[derive(Debug, Default)]
struct F125State {
    motion: Option<MotionFields>,
    status: Option<CarStatusFields>,
    lap: Option<LapDataFields>,
}

fn project_frame(
    t: &CarTelemetryFields,
    state: &F125State,
    suggested_gear: i8,
) -> TelemetryFrame {
    let timestamp_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);

    let surface = reorder_wheels(t.tyres_surface_temp_c);
    let brakes = reorder_wheels(t.brakes_temp_c);
    let pressure = reorder_wheels(t.tyres_pressure_kpa);
    let wheels = Wheels {
        fl: Some(wheel_state(surface[0], brakes[0], pressure[0])),
        fr: Some(wheel_state(surface[1], brakes[1], pressure[1])),
        rl: Some(wheel_state(surface[2], brakes[2], pressure[2])),
        rr: Some(wheel_state(surface[3], brakes[3], pressure[3])),
    };

    let motion = state.motion.map(|m| Motion {
        accel_x: Some(m.g_lat * G_TO_MPS2),
        accel_y: Some(m.g_vert * G_TO_MPS2),
        accel_z: Some(m.g_lon * G_TO_MPS2),
        vel_x: Some(m.vel_x),
        vel_y: Some(m.vel_y),
        vel_z: Some(m.vel_z),
        yaw: Some(m.yaw),
        pitch: Some(m.pitch),
        roll: Some(m.roll),
    });
    let position = state.motion.map(|m| Position {
        x: m.world_x,
        y: m.world_y,
        z: m.world_z,
    });

    let session = state.lap.map(|l| Session {
        lap: Some(l.current_lap_num as u32),
        lap_time_ms: Some(l.current_lap_time_ms),
        best_lap_ms: None,
        // 0 is the sentinel for "no completed lap yet"; drop it so the UI
        // does not flash 00:00 between session start and first crossing.
        last_lap_ms: (l.last_lap_ms != 0).then_some(l.last_lap_ms),
        position: Some(l.car_position),
    });

    let fuel = state.status.map(|s| {
        let capacity_l = (s.fuel_capacity_kg / F1_FUEL_DENSITY_KG_PER_L).max(0.0);
        let in_tank_l = s.fuel_in_tank_kg / F1_FUEL_DENSITY_KG_PER_L;
        let used_l = (capacity_l - in_tank_l).max(0.0);
        let fraction = if s.fuel_capacity_kg > 0.0 {
            (s.fuel_in_tank_kg / s.fuel_capacity_kg).clamp(0.0, 1.0)
        } else {
            0.0
        };
        Fuel {
            fraction,
            capacity_l: Some(capacity_l),
            used_l: Some(used_l),
        }
    });

    TelemetryFrame {
        source: SOURCE_ID.to_string(),
        timestamp_ms,
        slip_convention: SlipConvention::F1,
        speed_mps: Some(f32::from(t.speed_kph) * KPH_TO_MPS),
        rpm: Some(f32::from(t.engine_rpm)),
        max_rpm: state.status.map(|s| f32::from(s.max_rpm)),
        gear: Some(t.gear),
        throttle: Some(t.throttle),
        brake: Some(t.brake),
        clutch: Some(f32::from(t.clutch_pct) / 100.0),
        steering: Some(t.steer),
        rev_lights_percent: Some(t.rev_lights_percent),
        rev_lights_bit_value: Some(t.rev_lights_bit_value),
        // 0 is F1's sentinel for "no suggestion"; surface it as `None` so
        // consumers can compare against the actual gear without knowing the
        // protocol detail.
        suggested_gear: (suggested_gear != 0).then_some(suggested_gear),
        motion,
        wheels: Some(wheels),
        session,
        position,
        fuel,
    }
}

fn wheel_state(surface_c: u8, brake_c: u16, pressure_kpa: f32) -> WheelState {
    WheelState {
        speed_rps: None,
        slip_ratio: None,
        surface_temp_c: Some(f32::from(surface_c)),
        brake_temp_c: Some(f32::from(brake_c)),
        tire_pressure_kpa: Some(pressure_kpa),
    }
}

#[cfg(test)]
mod tests {
    use futures::StreamExt;

    use super::*;
    use crate::parser::{
        CAR_MOTION_SIZE, CAR_STATUS_SIZE, CAR_TELEMETRY_SIZE, CAR_TELEMETRY_TRAILER_OFFSET,
        HEADER_LEN, LAP_DATA_SIZE,
    };
    use crate::source::VecPacketSource;

    fn header_bytes(packet_id: u8, player_idx: u8) -> Vec<u8> {
        let mut h = vec![0u8; HEADER_LEN];
        h[0..2].copy_from_slice(&2025u16.to_le_bytes());
        h[6] = packet_id;
        h[15..19].copy_from_slice(&0.0f32.to_le_bytes());
        h[27] = player_idx;
        h
    }

    fn motion_packet(player_idx: u8) -> Vec<u8> {
        let mut bytes = header_bytes(PACKET_ID_MOTION, player_idx);
        bytes.resize(HEADER_LEN + 22 * CAR_MOTION_SIZE, 0);
        let off = HEADER_LEN + (player_idx as usize) * CAR_MOTION_SIZE;
        bytes[off..off + 4].copy_from_slice(&10.0f32.to_le_bytes()); // x
        bytes[off + 4..off + 8].copy_from_slice(&20.0f32.to_le_bytes()); // y
        bytes[off + 8..off + 12].copy_from_slice(&30.0f32.to_le_bytes()); // z
        bytes[off + 36..off + 40].copy_from_slice(&1.0f32.to_le_bytes()); // g_lat
        bytes[off + 40..off + 44].copy_from_slice(&2.0f32.to_le_bytes()); // g_lon
        bytes[off + 44..off + 48].copy_from_slice(&0.5f32.to_le_bytes()); // g_vert
        bytes
    }

    fn status_packet(player_idx: u8) -> Vec<u8> {
        let mut bytes = header_bytes(PACKET_ID_CAR_STATUS, player_idx);
        bytes.resize(HEADER_LEN + 22 * CAR_STATUS_SIZE, 0);
        let off = HEADER_LEN + (player_idx as usize) * CAR_STATUS_SIZE;
        bytes[off + 5..off + 9].copy_from_slice(&74.5f32.to_le_bytes()); // in tank kg
        bytes[off + 9..off + 13].copy_from_slice(&110.0f32.to_le_bytes()); // capacity kg
        bytes[off + 17..off + 19].copy_from_slice(&15000u16.to_le_bytes()); // max rpm
        bytes
    }

    fn lap_packet(player_idx: u8) -> Vec<u8> {
        let mut bytes = header_bytes(PACKET_ID_LAP_DATA, player_idx);
        bytes.resize(HEADER_LEN + 22 * LAP_DATA_SIZE, 0);
        let off = HEADER_LEN + (player_idx as usize) * LAP_DATA_SIZE;
        bytes[off..off + 4].copy_from_slice(&82_000u32.to_le_bytes()); // last lap ms
        bytes[off + 4..off + 8].copy_from_slice(&5_000u32.to_le_bytes()); // current
        bytes[off + 32] = 4; // position
        bytes[off + 33] = 2; // current lap
        bytes
    }

    fn telemetry_packet(player_idx: u8) -> Vec<u8> {
        let mut bytes = header_bytes(PACKET_ID_CAR_TELEMETRY, player_idx);
        // 22 car blocks + 3-byte trailer (mfdPanelIndex, secondary, suggestedGear).
        bytes.resize(CAR_TELEMETRY_TRAILER_OFFSET + 3, 0);
        let off = HEADER_LEN + (player_idx as usize) * CAR_TELEMETRY_SIZE;
        bytes[off..off + 2].copy_from_slice(&300u16.to_le_bytes()); // 300 kph
        bytes[off + 2..off + 6].copy_from_slice(&0.5f32.to_le_bytes()); // throttle
        bytes[off + 6..off + 10].copy_from_slice(&0.1f32.to_le_bytes()); // steer
        bytes[off + 10..off + 14].copy_from_slice(&0.2f32.to_le_bytes()); // brake
        bytes[off + 14] = 25; // clutch
        bytes[off + 15] = 5i8 as u8;
        bytes[off + 16..off + 18].copy_from_slice(&11000u16.to_le_bytes()); // rpm
        bytes[off + 19] = 72; // revLightsPercent
        bytes[off + 20..off + 22].copy_from_slice(&0x00FFu16.to_le_bytes()); // 8 LEDs lit
                                                                            // [RL, RR, FL, FR] brakes °C
        for (i, t) in [400u16, 410, 500, 510].iter().enumerate() {
            bytes[off + 22 + i * 2..off + 24 + i * 2].copy_from_slice(&t.to_le_bytes());
        }
        // [RL, RR, FL, FR] surface °C
        bytes[off + 30..off + 34].copy_from_slice(&[80, 81, 90, 91]);
        // [RL, RR, FL, FR] pressure
        for (i, p) in [200.0f32, 201.0, 210.0, 211.0].iter().enumerate() {
            bytes[off + 40 + i * 4..off + 44 + i * 4].copy_from_slice(&p.to_le_bytes());
        }
        // Trailer: m_suggestedGear at +2 from end-of-array.
        let trailer = CAR_TELEMETRY_TRAILER_OFFSET;
        bytes[trailer + 2] = 6i8 as u8;
        bytes
    }

    #[test]
    fn project_frame_converts_units_and_carries_cached_state() {
        let motion_pkt = motion_packet(0);
        let status_pkt = status_packet(0);
        let lap_pkt = lap_packet(0);
        let tel_pkt = telemetry_packet(0);
        let state = F125State {
            motion: Some(parse_motion(&motion_pkt, &parse_header(&motion_pkt).unwrap()).unwrap()),
            status: Some(
                parse_car_status(&status_pkt, &parse_header(&status_pkt).unwrap()).unwrap(),
            ),
            lap: Some(parse_lap_data(&lap_pkt, &parse_header(&lap_pkt).unwrap()).unwrap()),
        };
        let t = parse_car_telemetry(&tel_pkt, &parse_header(&tel_pkt).unwrap()).unwrap();
        let suggested = parse_suggested_gear(&tel_pkt);

        let frame = project_frame(&t, &state, suggested);

        assert_eq!(frame.source, "f1-25");
        assert_eq!(frame.slip_convention, SlipConvention::F1);

        let speed = frame.speed_mps.unwrap();
        assert!((speed - 300.0 * KPH_TO_MPS).abs() < 1e-4, "speed {speed}");
        assert_eq!(frame.gear, Some(5));
        assert_eq!(frame.rpm, Some(11000.0));
        assert_eq!(frame.max_rpm, Some(15000.0));
        assert!((frame.clutch.unwrap() - 0.25).abs() < 1e-6);
        assert_eq!(frame.throttle, Some(0.5));
        assert_eq!(frame.brake, Some(0.2));
        assert_eq!(frame.rev_lights_percent, Some(72));
        assert_eq!(frame.rev_lights_bit_value, Some(0x00FF));
        assert_eq!(frame.suggested_gear, Some(6));

        // Wheels reordered from [RL,RR,FL,FR] to [FL,FR,RL,RR].
        let w = frame.wheels.unwrap();
        let fl = w.fl.unwrap();
        let fr = w.fr.unwrap();
        let rl = w.rl.unwrap();
        let rr = w.rr.unwrap();
        assert_eq!(fl.surface_temp_c, Some(90.0));
        assert_eq!(fr.surface_temp_c, Some(91.0));
        assert_eq!(rl.surface_temp_c, Some(80.0));
        assert_eq!(rr.surface_temp_c, Some(81.0));
        assert_eq!(fl.brake_temp_c, Some(500.0));
        assert_eq!(rr.tire_pressure_kpa, Some(201.0));

        // G-forces converted g -> m/s^2 with axis mapping accel_z = longitudinal.
        let motion = frame.motion.unwrap();
        assert!((motion.accel_x.unwrap() - 1.0 * G_TO_MPS2).abs() < 1e-3);
        assert!((motion.accel_z.unwrap() - 2.0 * G_TO_MPS2).abs() < 1e-3);
        assert!((motion.accel_y.unwrap() - 0.5 * G_TO_MPS2).abs() < 1e-3);

        // Position passes through.
        let p = frame.position.unwrap();
        assert_eq!((p.x, p.y, p.z), (10.0, 20.0, 30.0));

        // Fuel: 74.5 kg / 110 kg fraction; capacity 110/0.745 L.
        let fuel = frame.fuel.unwrap();
        assert!((fuel.fraction - (74.5 / 110.0)).abs() < 1e-6);
        let expected_capacity = 110.0 / F1_FUEL_DENSITY_KG_PER_L;
        assert!((fuel.capacity_l.unwrap() - expected_capacity).abs() < 1e-3);
        let expected_used = expected_capacity - 74.5 / F1_FUEL_DENSITY_KG_PER_L;
        assert!((fuel.used_l.unwrap() - expected_used).abs() < 1e-3);

        // Session.
        let s = frame.session.unwrap();
        assert_eq!(s.lap, Some(2));
        assert_eq!(s.lap_time_ms, Some(5_000));
        assert_eq!(s.last_lap_ms, Some(82_000));
        assert_eq!(s.position, Some(4));
    }

    #[test]
    fn project_frame_drops_zero_last_lap_ms_sentinel() {
        let mut state = F125State::default();
        let mut bytes = lap_packet(0);
        let off = HEADER_LEN;
        bytes[off..off + 4].copy_from_slice(&0u32.to_le_bytes());
        state.lap = Some(parse_lap_data(&bytes, &parse_header(&bytes).unwrap()).unwrap());
        let t = parse_car_telemetry(
            &telemetry_packet(0),
            &parse_header(&telemetry_packet(0)).unwrap(),
        )
        .unwrap();

        let frame = project_frame(&t, &state, 0);
        assert_eq!(frame.session.unwrap().last_lap_ms, None);
    }

    #[test]
    fn project_frame_maps_zero_suggested_gear_to_none() {
        let state = F125State::default();
        let tel_pkt = telemetry_packet(0);
        let t = parse_car_telemetry(&tel_pkt, &parse_header(&tel_pkt).unwrap()).unwrap();
        let frame = project_frame(&t, &state, 0);
        assert_eq!(frame.suggested_gear, None);
    }

    #[test]
    fn handle_datagram_emits_only_on_car_telemetry() {
        let mut state = F125State::default();
        assert!(handle_datagram(&motion_packet(0), &mut state, false).is_none());
        assert!(handle_datagram(&status_packet(0), &mut state, false).is_none());
        assert!(handle_datagram(&lap_packet(0), &mut state, false).is_none());
        let out = handle_datagram(&telemetry_packet(0), &mut state, false);
        let frame = out.expect("frame").expect("ok");
        assert_eq!(frame.source, "f1-25");
        assert!(frame.motion.is_some(), "motion must be carried forward");
        assert!(frame.fuel.is_some(), "fuel must be carried forward");
    }

    #[tokio::test]
    async fn loop_yields_frames_from_scripted_source_and_exits_on_cancel() {
        let packets = vec![
            motion_packet(0),
            status_packet(0),
            lap_packet(0),
            telemetry_packet(0),
            telemetry_packet(0),
        ];
        let source = VecPacketSource::new(packets);
        let cancel = CancellationToken::new();
        let mut stream = spawn_loop(Box::new(source), cancel.clone(), 20777, false);

        let f1 = stream.next().await.expect("frame1").expect("ok");
        let f2 = stream.next().await.expect("frame2").expect("ok");
        assert_eq!(f1.source, "f1-25");
        assert_eq!(f2.source, "f1-25");
        assert_eq!(f1.slip_convention, SlipConvention::F1);

        cancel.cancel();
        let tail = tokio::time::timeout(std::time::Duration::from_secs(2), async {
            while stream.next().await.is_some() {}
        })
        .await;
        assert!(tail.is_ok(), "stream did not terminate after cancel");
    }

    #[tokio::test]
    async fn malformed_packet_surfaces_parse_error_then_loop_continues() {
        let packets = vec![
            vec![0u8; 4], // way too short, header parse fails
            telemetry_packet(0),
        ];
        let source = VecPacketSource::new(packets);
        let cancel = CancellationToken::new();
        let mut stream = spawn_loop(Box::new(source), cancel.clone(), 20777, false);

        let first = stream.next().await.expect("first item");
        assert!(matches!(first, Err(AdapterError::Parse(_))));

        let second = stream.next().await.expect("second item");
        assert!(second.is_ok(), "loop must keep going after parse error");

        cancel.cancel();
    }

    /// Mirrors the app's default `EnvFilter` in `src-tauri/src/main.rs`. If
    /// that string changes, this constant must follow so the regression
    /// keeps pinning real-world visibility of `log_packets`.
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
            let mut state = F125State::default();
            handle_datagram(&motion_packet(0), &mut state, log_packets);
        });
        let bytes = buf.lock().unwrap().clone();
        String::from_utf8(bytes).unwrap()
    }

    #[test]
    fn log_packets_true_emits_raw_event_under_default_filter() {
        let captured = capture_handle_datagram(true);
        assert!(
            captured.contains("f1_25 raw"),
            "log_packets=true must surface the raw-bytes event under the app's default filter; captured: {captured}"
        );
    }

    #[test]
    fn log_packets_false_suppresses_raw_event_under_default_filter() {
        let captured = capture_handle_datagram(false);
        assert!(
            !captured.contains("f1_25 raw"),
            "log_packets=false must not emit the raw-bytes event at info/debug; captured: {captured}"
        );
    }
}
