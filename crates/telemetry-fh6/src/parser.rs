//! Pure parsing for the Forza Horizon 6 "Data Out" 324-byte datagram.
//!
//! The layout is the FH5 "Horizon Dash" sled (0..232) plus 12 bytes of FH6
//! additions (`CarGroup` u32, `SmashableVelDiff` f32, `SmashableMass` f32)
//! inserted between `NumCylinders` (sled end) and `PositionX`, followed by
//! the rest of the FH5 dash trailing extension shifted by +12. The packet
//! length is fixed at 324 bytes, verified against captured-from-wire FH6
//! datagrams (see `tests/fixtures/fh6_packet_{a,b}.bin`). FH6 keeps wheel
//! arrays in `FL, FR, RL, RR` order so no reorder is needed.
//!
//! # Slip convention
//!
//! Forza emits a *normalised loss-of-grip scalar* for `TireSlipRatio*` and
//! `TireSlipAngle*` - **not** SAE slip. Frames produced from this parser must
//! be tagged with `SlipConvention::ForzaNormalized` so downstream analytics
//! cannot silently average them with F1's SAE slip ratios.

use telemetry_core::AdapterError;

/// FH6 datagrams are a single fixed-length packet. Anything other than this
/// length is treated as a structural error and surfaced as `Parse`. Verified
/// against captured-from-wire FH6 packets; supersedes the deferred 324-vs-336
/// contradiction in the research deliverable (336 was wrong).
pub(crate) const FH6_PACKET_LEN: usize = 324;

// --- Sled offsets (bytes 0..232, common across FM/FH "sled") ---------------
// Cited from research deliverable §2 "Field mapping (FH6)" plus the public
// Forza Data Out sled layout. The sled order is identical across FM5..FH6.
const OFF_ENGINE_MAX_RPM: usize = 8;
const OFF_CURRENT_ENGINE_RPM: usize = 16;
const OFF_ACCELERATION_X: usize = 20;
const OFF_ACCELERATION_Y: usize = 24;
const OFF_ACCELERATION_Z: usize = 28;
const OFF_VELOCITY_X: usize = 32;
const OFF_VELOCITY_Y: usize = 36;
const OFF_VELOCITY_Z: usize = 40;
const OFF_YAW: usize = 56;
const OFF_PITCH: usize = 60;
const OFF_ROLL: usize = 64;
// TireSlipRatio[FL, FR, RL, RR] - Forza-normalised, |x| > 1.0 = loss of grip.
const OFF_TIRE_SLIP_RATIO_FL: usize = 84;
const OFF_TIRE_SLIP_RATIO_FR: usize = 88;
const OFF_TIRE_SLIP_RATIO_RL: usize = 92;
const OFF_TIRE_SLIP_RATIO_RR: usize = 96;

// --- FH6 dash offsets (bytes 232..324) -------------------------------------
// FH6 inserts 12 bytes (CarGroup u32 @232, SmashableVelDiff f32 @236,
// SmashableMass f32 @240) between the sled end and the FH5 dash trailing
// extension, shifting every classic FH5 dash field by +12. Verified
// byte-for-byte against `tests/fixtures/fh6_packet_{a,b}.bin`.
const OFF_POSITION_X: usize = 244;
const OFF_POSITION_Y: usize = 248;
const OFF_POSITION_Z: usize = 252;
const OFF_SPEED_MPS: usize = 256;
// TireTemp[FL, FR, RL, RR] - Fahrenheit.
const OFF_TIRE_TEMP_FL: usize = 268;
const OFF_TIRE_TEMP_FR: usize = 272;
const OFF_TIRE_TEMP_RL: usize = 276;
const OFF_TIRE_TEMP_RR: usize = 280;
const OFF_FUEL_FRACTION: usize = 288;
const OFF_BEST_LAP_S: usize = 296;
const OFF_LAST_LAP_S: usize = 300;
const OFF_CURRENT_LAP_S: usize = 304;
const OFF_LAP_NUMBER: usize = 312;
const OFF_RACE_POSITION: usize = 314;
const OFF_ACCEL_U8: usize = 315;
const OFF_BRAKE_U8: usize = 316;
const OFF_CLUTCH_U8: usize = 317;
const OFF_GEAR: usize = 319;
const OFF_STEER_I8: usize = 320;

/// Decoded FH6 fields, organised by sub-record for readability. The adapter
/// projects this into a `TelemetryFrame` - this struct is the parse boundary
/// per "Parse Don't Validate".
#[derive(Debug, Clone, Copy)]
pub(crate) struct Fh6FrameFields {
    pub motion: Fh6Motion,
    pub wheels: Fh6Wheels,
    pub car: Fh6Car,
    pub lap: Fh6Lap,
}

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Fh6Motion {
    pub world_x: f32,
    pub world_y: f32,
    pub world_z: f32,
    pub accel_x_mps2: f32,
    pub accel_y_mps2: f32,
    pub accel_z_mps2: f32,
    pub vel_x: f32,
    pub vel_y: f32,
    pub vel_z: f32,
    pub yaw: f32,
    pub pitch: f32,
    pub roll: f32,
}

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Fh6Wheels {
    /// FH6 native order is `[FL, FR, RL, RR]` - matches the frame contract,
    /// no reorder needed.
    pub slip_ratio: [f32; 4],
    pub tire_temp_f: [f32; 4],
}

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Fh6Car {
    pub speed_mps: f32,
    pub engine_rpm: f32,
    pub max_rpm: f32,
    pub gear: i8,
    pub accel_u8: u8,
    pub brake_u8: u8,
    pub clutch_u8: u8,
    pub steer_i8: i8,
    pub fuel_fraction: f32,
}

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Fh6Lap {
    /// FH6 numbers laps from 0; the projection adds 1 to surface a 1-indexed
    /// lap to the rest of the system.
    pub lap_number_zero_indexed: u16,
    pub race_position: u8,
    pub current_lap_s: f32,
    pub last_lap_s: f32,
    pub best_lap_s: f32,
}

pub(crate) fn parse_fh6(bytes: &[u8]) -> Result<Fh6FrameFields, AdapterError> {
    if bytes.len() != FH6_PACKET_LEN {
        return Err(AdapterError::Parse(format!(
            "FH6 datagram length {} B, expected {} B",
            bytes.len(),
            FH6_PACKET_LEN
        )));
    }

    let motion = Fh6Motion {
        world_x: f32_at(bytes, OFF_POSITION_X),
        world_y: f32_at(bytes, OFF_POSITION_Y),
        world_z: f32_at(bytes, OFF_POSITION_Z),
        accel_x_mps2: f32_at(bytes, OFF_ACCELERATION_X),
        accel_y_mps2: f32_at(bytes, OFF_ACCELERATION_Y),
        accel_z_mps2: f32_at(bytes, OFF_ACCELERATION_Z),
        vel_x: f32_at(bytes, OFF_VELOCITY_X),
        vel_y: f32_at(bytes, OFF_VELOCITY_Y),
        vel_z: f32_at(bytes, OFF_VELOCITY_Z),
        yaw: f32_at(bytes, OFF_YAW),
        pitch: f32_at(bytes, OFF_PITCH),
        roll: f32_at(bytes, OFF_ROLL),
    };
    let wheels = Fh6Wheels {
        slip_ratio: [
            f32_at(bytes, OFF_TIRE_SLIP_RATIO_FL),
            f32_at(bytes, OFF_TIRE_SLIP_RATIO_FR),
            f32_at(bytes, OFF_TIRE_SLIP_RATIO_RL),
            f32_at(bytes, OFF_TIRE_SLIP_RATIO_RR),
        ],
        tire_temp_f: [
            f32_at(bytes, OFF_TIRE_TEMP_FL),
            f32_at(bytes, OFF_TIRE_TEMP_FR),
            f32_at(bytes, OFF_TIRE_TEMP_RL),
            f32_at(bytes, OFF_TIRE_TEMP_RR),
        ],
    };
    let car = Fh6Car {
        speed_mps: f32_at(bytes, OFF_SPEED_MPS),
        engine_rpm: f32_at(bytes, OFF_CURRENT_ENGINE_RPM),
        max_rpm: f32_at(bytes, OFF_ENGINE_MAX_RPM),
        // Gear is one byte; reading as `i8` (via bit-cast) lets the documented
        // `-1 = reverse` value round-trip when the game emits the signed form.
        gear: bytes[OFF_GEAR] as i8,
        accel_u8: bytes[OFF_ACCEL_U8],
        brake_u8: bytes[OFF_BRAKE_U8],
        clutch_u8: bytes[OFF_CLUTCH_U8],
        steer_i8: bytes[OFF_STEER_I8] as i8,
        fuel_fraction: f32_at(bytes, OFF_FUEL_FRACTION),
    };
    let lap = Fh6Lap {
        lap_number_zero_indexed: u16_at(bytes, OFF_LAP_NUMBER),
        race_position: bytes[OFF_RACE_POSITION],
        current_lap_s: f32_at(bytes, OFF_CURRENT_LAP_S),
        last_lap_s: f32_at(bytes, OFF_LAST_LAP_S),
        best_lap_s: f32_at(bytes, OFF_BEST_LAP_S),
    };

    Ok(Fh6FrameFields {
        motion,
        wheels,
        car,
        lap,
    })
}

#[inline]
fn u16_at(bytes: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([bytes[off], bytes[off + 1]])
}

#[inline]
fn f32_at(bytes: &[u8], off: usize) -> f32 {
    f32::from_le_bytes([bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]])
}

pub(crate) fn hex_preview(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push_str(&format!("{:02x}", b));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn buffer_with(modifier: impl FnOnce(&mut [u8])) -> Vec<u8> {
        let mut bytes = vec![0u8; FH6_PACKET_LEN];
        modifier(&mut bytes);
        bytes
    }

    #[test]
    fn rejects_short_datagram() {
        let err = parse_fh6(&[0u8; FH6_PACKET_LEN - 1]).unwrap_err();
        assert!(matches!(err, AdapterError::Parse(_)));
    }

    #[test]
    fn rejects_long_datagram() {
        let err = parse_fh6(&[0u8; FH6_PACKET_LEN + 1]).unwrap_err();
        assert!(matches!(err, AdapterError::Parse(_)));
    }

    #[test]
    fn exact_length_decodes_successfully() {
        let bytes = vec![0u8; FH6_PACKET_LEN];
        let parsed = parse_fh6(&bytes).expect("324 B must parse");
        assert_eq!(parsed.car.gear, 0);
        assert_eq!(parsed.lap.lap_number_zero_indexed, 0);
    }

    #[test]
    fn decodes_known_buffer_at_documented_offsets() {
        let bytes = buffer_with(|b| {
            b[OFF_ENGINE_MAX_RPM..OFF_ENGINE_MAX_RPM + 4].copy_from_slice(&8000.0f32.to_le_bytes());
            b[OFF_CURRENT_ENGINE_RPM..OFF_CURRENT_ENGINE_RPM + 4]
                .copy_from_slice(&5500.0f32.to_le_bytes());
            b[OFF_ACCELERATION_X..OFF_ACCELERATION_X + 4].copy_from_slice(&1.0f32.to_le_bytes());
            b[OFF_ACCELERATION_Y..OFF_ACCELERATION_Y + 4].copy_from_slice(&9.8f32.to_le_bytes());
            b[OFF_ACCELERATION_Z..OFF_ACCELERATION_Z + 4].copy_from_slice(&(-2.5f32).to_le_bytes());
            b[OFF_TIRE_SLIP_RATIO_FL..OFF_TIRE_SLIP_RATIO_FL + 4]
                .copy_from_slice(&0.1f32.to_le_bytes());
            b[OFF_TIRE_SLIP_RATIO_FR..OFF_TIRE_SLIP_RATIO_FR + 4]
                .copy_from_slice(&0.2f32.to_le_bytes());
            b[OFF_TIRE_SLIP_RATIO_RL..OFF_TIRE_SLIP_RATIO_RL + 4]
                .copy_from_slice(&0.3f32.to_le_bytes());
            b[OFF_TIRE_SLIP_RATIO_RR..OFF_TIRE_SLIP_RATIO_RR + 4]
                .copy_from_slice(&0.4f32.to_le_bytes());
            b[OFF_POSITION_X..OFF_POSITION_X + 4].copy_from_slice(&123.0f32.to_le_bytes());
            b[OFF_POSITION_Y..OFF_POSITION_Y + 4].copy_from_slice(&4.5f32.to_le_bytes());
            b[OFF_POSITION_Z..OFF_POSITION_Z + 4].copy_from_slice(&(-67.0f32).to_le_bytes());
            b[OFF_SPEED_MPS..OFF_SPEED_MPS + 4].copy_from_slice(&55.0f32.to_le_bytes());
            b[OFF_TIRE_TEMP_FL..OFF_TIRE_TEMP_FL + 4].copy_from_slice(&212.0f32.to_le_bytes()); // 100 °C
            b[OFF_TIRE_TEMP_FR..OFF_TIRE_TEMP_FR + 4].copy_from_slice(&194.0f32.to_le_bytes()); // 90 °C
            b[OFF_TIRE_TEMP_RL..OFF_TIRE_TEMP_RL + 4].copy_from_slice(&176.0f32.to_le_bytes()); // 80 °C
            b[OFF_TIRE_TEMP_RR..OFF_TIRE_TEMP_RR + 4].copy_from_slice(&32.0f32.to_le_bytes()); //  0 °C
            b[OFF_FUEL_FRACTION..OFF_FUEL_FRACTION + 4].copy_from_slice(&0.5f32.to_le_bytes());
            b[OFF_LAST_LAP_S..OFF_LAST_LAP_S + 4].copy_from_slice(&75.25f32.to_le_bytes());
            b[OFF_CURRENT_LAP_S..OFF_CURRENT_LAP_S + 4].copy_from_slice(&12.5f32.to_le_bytes());
            b[OFF_BEST_LAP_S..OFF_BEST_LAP_S + 4].copy_from_slice(&72.0f32.to_le_bytes());
            b[OFF_LAP_NUMBER..OFF_LAP_NUMBER + 2].copy_from_slice(&3u16.to_le_bytes());
            b[OFF_RACE_POSITION] = 5;
            b[OFF_ACCEL_U8] = 255;
            b[OFF_BRAKE_U8] = 0;
            b[OFF_CLUTCH_U8] = 128;
            b[OFF_GEAR] = (-1i8) as u8;
            b[OFF_STEER_I8] = (-64i8) as u8;
        });

        let p = parse_fh6(&bytes).unwrap();
        assert_eq!(p.car.engine_rpm, 5500.0);
        assert_eq!(p.car.max_rpm, 8000.0);
        assert_eq!(p.motion.accel_x_mps2, 1.0);
        assert_eq!(p.motion.accel_y_mps2, 9.8);
        assert_eq!(p.motion.accel_z_mps2, -2.5);
        assert_eq!(p.wheels.slip_ratio, [0.1, 0.2, 0.3, 0.4]);
        assert_eq!(p.motion.world_x, 123.0);
        assert_eq!(p.motion.world_z, -67.0);
        assert_eq!(p.car.speed_mps, 55.0);
        assert_eq!(p.wheels.tire_temp_f, [212.0, 194.0, 176.0, 32.0]);
        assert_eq!(p.car.fuel_fraction, 0.5);
        assert_eq!(p.lap.last_lap_s, 75.25);
        assert_eq!(p.lap.current_lap_s, 12.5);
        assert_eq!(p.lap.lap_number_zero_indexed, 3);
        assert_eq!(p.lap.race_position, 5);
        assert_eq!(p.car.accel_u8, 255);
        assert_eq!(p.car.clutch_u8, 128);
        assert_eq!(
            p.car.gear, -1,
            "FH gear must round-trip the signed reverse encoding"
        );
        assert_eq!(p.car.steer_i8, -64);
    }

    /// Captured-from-wire FH6 datagrams. Pins the +12 dash shift against real
    /// game traffic: if anyone reverts an offset to the FH5 layout, the values
    /// these tests assert (speed ~22 m/s, gear 2, throttle 164/255) will
    /// collapse to garbage (e.g. speed reads the PositionX f32 instead) and
    /// fail loudly. Bytes were captured during active driving; RPM and pedals
    /// reflect that, not idle.
    const FIXTURE_A: &[u8] = include_bytes!("../tests/fixtures/fh6_packet_a.bin");
    const FIXTURE_B: &[u8] = include_bytes!("../tests/fixtures/fh6_packet_b.bin");

    #[test]
    fn fixture_a_decodes_to_expected_dash_values() {
        let p = parse_fh6(FIXTURE_A).expect("fixture A must parse at 324 B");
        assert!((p.car.engine_rpm - 8003.077).abs() < 0.01);
        assert!((p.car.speed_mps - 22.014).abs() < 0.01);
        assert_eq!(p.car.gear, 2);
        assert_eq!(p.car.accel_u8, 164);
        assert_eq!(p.car.brake_u8, 0);
        assert_eq!(p.car.clutch_u8, 0);
        assert_eq!(p.car.steer_i8, 19);
        assert_eq!(p.car.fuel_fraction, 1.0);
        assert_eq!(p.lap.lap_number_zero_indexed, 0);
    }

    #[test]
    fn fixture_b_decodes_to_expected_dash_values() {
        let p = parse_fh6(FIXTURE_B).expect("fixture B must parse at 324 B");
        assert!((p.car.engine_rpm - 8168.938).abs() < 0.01);
        assert!((p.car.speed_mps - 22.020).abs() < 0.01);
        assert_eq!(p.car.gear, 2);
        assert_eq!(p.car.accel_u8, 164);
        assert_eq!(p.car.brake_u8, 0);
        assert_eq!(p.car.steer_i8, 18);
        assert_eq!(p.car.fuel_fraction, 1.0);
    }
}
