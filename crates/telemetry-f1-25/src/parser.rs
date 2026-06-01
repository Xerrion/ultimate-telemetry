//! Pure parsing for F1 25 UDP packets.
//!
//! Layouts are taken from the F1 24 spec (per-car block sizes unchanged in 25
//! per the research deliverable); see comments at each `parse_*` site for the
//! exact offsets used. The parser is byte-exact and side-effect free - all
//! cross-packet bookkeeping and frame projection lives in `adapter.rs`.

use telemetry_core::AdapterError;

/// Header size for the 2023/2024/2025 packet family (m_packetFormat ..
/// m_secondaryPlayerCarIndex, inclusive).
pub(crate) const HEADER_LEN: usize = 29;

/// Per-car block sizes. CarMotion and CarTelemetry are byte-exact from the
/// spec; CarStatus and LapData use the F1 24 sizes as the documented baseline.
/// All field reads bounds-check against the player slice so a layout shift in
/// F1 25 surfaces as `AdapterError::Parse` rather than silent corruption.
pub(crate) const CAR_MOTION_SIZE: usize = 60;
pub(crate) const CAR_TELEMETRY_SIZE: usize = 60;
pub(crate) const CAR_STATUS_SIZE: usize = 55;
pub(crate) const LAP_DATA_SIZE: usize = 57;

/// Offset of the CarTelemetry packet trailer (the bytes after the 22-car
/// array): `m_mfdPanelIndex`, `m_mfdPanelIndexSecondaryPlayer`, `m_suggestedGear`.
pub(crate) const CAR_TELEMETRY_TRAILER_OFFSET: usize = HEADER_LEN + 22 * CAR_TELEMETRY_SIZE;

pub(crate) const PACKET_ID_MOTION: u8 = 0;
pub(crate) const PACKET_ID_SESSION: u8 = 1;
pub(crate) const PACKET_ID_LAP_DATA: u8 = 2;
pub(crate) const PACKET_ID_CAR_TELEMETRY: u8 = 6;
pub(crate) const PACKET_ID_CAR_STATUS: u8 = 7;

/// F1 reports `m_fuelInTank` / `m_fuelCapacity` in kilograms; the frame
/// contract carries litres. Convert with petrol density at racing fuel temps.
pub(crate) const F1_FUEL_DENSITY_KG_PER_L: f32 = 0.745;

/// One g in m/s^2. F1 emits g-forces in g; the frame contract is m/s^2.
pub(crate) const G_TO_MPS2: f32 = 9.806_65;

#[derive(Debug, Clone, Copy)]
pub(crate) struct PacketHeader {
    pub packet_id: u8,
    pub player_car_index: u8,
}

pub(crate) fn parse_header(bytes: &[u8]) -> Result<PacketHeader, AdapterError> {
    if bytes.len() < HEADER_LEN {
        return Err(AdapterError::Parse(format!(
            "datagram {} B shorter than header ({} B)",
            bytes.len(),
            HEADER_LEN
        )));
    }
    // Offsets per F1 23+ header layout:
    //   0: m_packetFormat u16
    //   2: m_gameYear u8
    //   3: m_gameMajorVersion u8
    //   4: m_gameMinorVersion u8
    //   5: m_packetVersion u8
    //   6: m_packetId u8
    //   7: m_sessionUID u64
    //  15: m_sessionTime f32
    //  19: m_frameIdentifier u32
    //  23: m_overallFrameIdentifier u32
    //  27: m_playerCarIndex u8
    //  28: m_secondaryPlayerCarIndex u8
    Ok(PacketHeader {
        packet_id: bytes[6],
        player_car_index: bytes[27],
    })
}

/// Player slice for a per-car packet. Returns `Err` if the datagram is too
/// short to cover the player's record at the documented per-car size.
pub(crate) fn player_slice<'a>(
    bytes: &'a [u8],
    header: &PacketHeader,
    per_car_size: usize,
    packet_name: &'static str,
) -> Result<&'a [u8], AdapterError> {
    let start = HEADER_LEN + (header.player_car_index as usize) * per_car_size;
    let end = start + per_car_size;
    if bytes.len() < end {
        return Err(AdapterError::Parse(format!(
            "{packet_name} truncated: need {end} B for player_idx {}, got {}",
            header.player_car_index,
            bytes.len()
        )));
    }
    Ok(&bytes[start..end])
}

/// F1 wheel order in every per-wheel array is `[RL, RR, FL, FR]`. The frame
/// contract is `[FL, FR, RL, RR]`. Reorder via fixed indices.
const F1_WHEEL_REORDER: [usize; 4] = [2, 3, 0, 1];

pub(crate) fn reorder_wheels<T: Copy>(rl_rr_fl_fr: [T; 4]) -> [T; 4] {
    [
        rl_rr_fl_fr[F1_WHEEL_REORDER[0]],
        rl_rr_fl_fr[F1_WHEEL_REORDER[1]],
        rl_rr_fl_fr[F1_WHEEL_REORDER[2]],
        rl_rr_fl_fr[F1_WHEEL_REORDER[3]],
    ]
}

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct MotionFields {
    pub world_x: f32,
    pub world_y: f32,
    pub world_z: f32,
    pub g_lat: f32,
    pub g_lon: f32,
    pub g_vert: f32,
    pub yaw: f32,
    pub pitch: f32,
    pub roll: f32,
    pub vel_x: f32,
    pub vel_y: f32,
    pub vel_z: f32,
}

pub(crate) fn parse_motion(
    bytes: &[u8],
    header: &PacketHeader,
) -> Result<MotionFields, AdapterError> {
    let car = player_slice(bytes, header, CAR_MOTION_SIZE, "CarMotion")?;
    // CarMotionData (60 B) offsets:
    //   0: m_worldPositionX f32
    //   4: m_worldPositionY f32
    //   8: m_worldPositionZ f32
    //  12: m_worldVelocityX f32
    //  16: m_worldVelocityY f32
    //  20: m_worldVelocityZ f32
    //  24: m_worldForwardDirX i16 (skipped)
    //  ...
    //  36: m_gForceLateral f32
    //  40: m_gForceLongitudinal f32
    //  44: m_gForceVertical f32
    //  48: m_yaw f32
    //  52: m_pitch f32
    //  56: m_roll f32
    Ok(MotionFields {
        world_x: f32_at(car, 0),
        world_y: f32_at(car, 4),
        world_z: f32_at(car, 8),
        vel_x: f32_at(car, 12),
        vel_y: f32_at(car, 16),
        vel_z: f32_at(car, 20),
        g_lat: f32_at(car, 36),
        g_lon: f32_at(car, 40),
        g_vert: f32_at(car, 44),
        yaw: f32_at(car, 48),
        pitch: f32_at(car, 52),
        roll: f32_at(car, 56),
    })
}

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct CarTelemetryFields {
    pub speed_kph: u16,
    pub throttle: f32,
    pub steer: f32,
    pub brake: f32,
    pub clutch_pct: u8,
    pub gear: i8,
    pub engine_rpm: u16,
    /// 0..=100, rev-lights "fill" percentage emitted by the game.
    pub rev_lights_percent: u8,
    /// 15-bit LED bitfield; bit 0 = leftmost LED, bit 14 = rightmost.
    pub rev_lights_bit_value: u16,
    /// `[RL, RR, FL, FR]` Celsius.
    pub brakes_temp_c: [u16; 4],
    /// `[RL, RR, FL, FR]` Celsius.
    pub tyres_surface_temp_c: [u8; 4],
    /// `[RL, RR, FL, FR]` kPa.
    pub tyres_pressure_kpa: [f32; 4],
}

pub(crate) fn parse_car_telemetry(
    bytes: &[u8],
    header: &PacketHeader,
) -> Result<CarTelemetryFields, AdapterError> {
    let car = player_slice(bytes, header, CAR_TELEMETRY_SIZE, "CarTelemetry")?;
    // CarTelemetryData (60 B) offsets:
    //   0: m_speed u16 (kph)
    //   2: m_throttle f32 (0..1)
    //   6: m_steer f32 (-1..1)
    //  10: m_brake f32 (0..1)
    //  14: m_clutch u8 (0..100)
    //  15: m_gear i8 (-1=R, 0=N, 1..8)
    //  16: m_engineRPM u16
    //  18: m_drs u8
    //  19: m_revLightsPercent u8
    //  20: m_revLightsBitValue u16
    //  22: m_brakesTemperature[4] u16
    //  30: m_tyresSurfaceTemperature[4] u8
    //  34: m_tyresInnerTemperature[4] u8
    //  38: m_engineTemperature u16
    //  40: m_tyresPressure[4] f32
    //  56: m_surfaceType[4] u8
    Ok(CarTelemetryFields {
        speed_kph: u16_at(car, 0),
        throttle: f32_at(car, 2),
        steer: f32_at(car, 6),
        brake: f32_at(car, 10),
        clutch_pct: car[14],
        gear: car[15] as i8,
        engine_rpm: u16_at(car, 16),
        rev_lights_percent: car[19],
        rev_lights_bit_value: u16_at(car, 20),
        brakes_temp_c: [
            u16_at(car, 22),
            u16_at(car, 24),
            u16_at(car, 26),
            u16_at(car, 28),
        ],
        tyres_surface_temp_c: [car[30], car[31], car[32], car[33]],
        tyres_pressure_kpa: [
            f32_at(car, 40),
            f32_at(car, 44),
            f32_at(car, 48),
            f32_at(car, 52),
        ],
    })
}

/// Reads `m_suggestedGear` from the CarTelemetry packet trailer (the bytes
/// after the 22-car array). Trailer layout in F1 25:
///   +0: m_mfdPanelIndex u8
///   +1: m_mfdPanelIndexSecondaryPlayer u8
///   +2: m_suggestedGear i8 (1..=8; 0 = "no suggestion")
/// Returns `Ok(0)` ("no suggestion") if the trailer byte is absent, so the
/// rest of the frame still projects when a non-conforming sender truncates.
pub(crate) fn parse_suggested_gear(bytes: &[u8]) -> i8 {
    let off = CAR_TELEMETRY_TRAILER_OFFSET + 2;
    if bytes.len() <= off {
        return 0;
    }
    bytes[off] as i8
}

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct CarStatusFields {
    pub fuel_in_tank_kg: f32,
    pub fuel_capacity_kg: f32,
    pub max_rpm: u16,
}

pub(crate) fn parse_car_status(
    bytes: &[u8],
    header: &PacketHeader,
) -> Result<CarStatusFields, AdapterError> {
    let car = player_slice(bytes, header, CAR_STATUS_SIZE, "CarStatus")?;
    // CarStatusData (55 B) offsets:
    //   0: m_tractionControl u8
    //   1: m_antiLockBrakes u8
    //   2: m_fuelMix u8
    //   3: m_frontBrakeBias u8
    //   4: m_pitLimiterStatus u8
    //   5: m_fuelInTank f32 (kg)
    //   9: m_fuelCapacity f32 (kg)
    //  13: m_fuelRemainingLaps f32
    //  17: m_maxRPM u16
    //  ...
    Ok(CarStatusFields {
        fuel_in_tank_kg: f32_at(car, 5),
        fuel_capacity_kg: f32_at(car, 9),
        max_rpm: u16_at(car, 17),
    })
}

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct LapDataFields {
    pub last_lap_ms: u32,
    pub current_lap_time_ms: u32,
    pub car_position: u8,
    pub current_lap_num: u8,
}

pub(crate) fn parse_lap_data(
    bytes: &[u8],
    header: &PacketHeader,
) -> Result<LapDataFields, AdapterError> {
    let car = player_slice(bytes, header, LAP_DATA_SIZE, "LapData")?;
    // LapData (~57 B, F1 24 baseline) offsets:
    //   0: m_lastLapTimeInMS u32
    //   4: m_currentLapTimeInMS u32
    //   8: m_sector1TimeMSPart u16
    //  10: m_sector1TimeMinutesPart u8
    //  11: m_sector2TimeMSPart u16
    //  13: m_sector2TimeMinutesPart u8
    //  14: m_deltaToCarInFrontMSPart u16
    //  16: m_deltaToCarInFrontMinutesPart u8
    //  17: m_deltaToRaceLeaderMSPart u16
    //  19: m_deltaToRaceLeaderMinutesPart u8
    //  20: m_lapDistance f32
    //  24: m_totalDistance f32
    //  28: m_safetyCarDelta f32
    //  32: m_carPosition u8
    //  33: m_currentLapNum u8
    Ok(LapDataFields {
        last_lap_ms: u32_at(car, 0),
        current_lap_time_ms: u32_at(car, 4),
        car_position: car[32],
        current_lap_num: car[33],
    })
}

#[inline]
fn u16_at(bytes: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([bytes[off], bytes[off + 1]])
}

#[inline]
fn u32_at(bytes: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]])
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

    fn build_header(packet_id: u8, player_idx: u8) -> Vec<u8> {
        let mut h = vec![0u8; HEADER_LEN];
        h[0..2].copy_from_slice(&2025u16.to_le_bytes());
        h[2] = 25; // gameYear
        h[3] = 1;
        h[4] = 0;
        h[5] = 1;
        h[6] = packet_id;
        h[7..15].copy_from_slice(&0u64.to_le_bytes());
        h[15..19].copy_from_slice(&1.5f32.to_le_bytes());
        h[19..23].copy_from_slice(&42u32.to_le_bytes());
        h[23..27].copy_from_slice(&42u32.to_le_bytes());
        h[27] = player_idx;
        h[28] = 255;
        h
    }

    #[test]
    fn header_parses_known_fields() {
        let bytes = build_header(PACKET_ID_CAR_TELEMETRY, 3);
        let h = parse_header(&bytes).unwrap();
        assert_eq!(h.packet_id, PACKET_ID_CAR_TELEMETRY);
        assert_eq!(h.player_car_index, 3);
    }

    #[test]
    fn header_short_packet_is_parse_error() {
        let err = parse_header(&[0u8; 8]).unwrap_err();
        assert!(matches!(err, AdapterError::Parse(_)));
    }

    #[test]
    fn car_telemetry_decodes_player_block_with_offset() {
        let player_idx = 2u8;
        let mut bytes = build_header(PACKET_ID_CAR_TELEMETRY, player_idx);
        bytes.resize(HEADER_LEN + 22 * CAR_TELEMETRY_SIZE, 0);
        let off = HEADER_LEN + (player_idx as usize) * CAR_TELEMETRY_SIZE;
        bytes[off..off + 2].copy_from_slice(&320u16.to_le_bytes()); // 320 kph
        bytes[off + 2..off + 6].copy_from_slice(&0.75f32.to_le_bytes());
        bytes[off + 6..off + 10].copy_from_slice(&(-0.25f32).to_le_bytes());
        bytes[off + 10..off + 14].copy_from_slice(&0.10f32.to_le_bytes());
        bytes[off + 14] = 50; // clutch
        bytes[off + 15] = 4i8 as u8;
        bytes[off + 16..off + 18].copy_from_slice(&11500u16.to_le_bytes());
        bytes[off + 19] = 88; // revLightsPercent
        bytes[off + 20..off + 22].copy_from_slice(&0x1FFFu16.to_le_bytes()); // 13 LEDs lit
        for (i, t) in [800u16, 810, 820, 830].iter().enumerate() {
            bytes[off + 22 + i * 2..off + 24 + i * 2].copy_from_slice(&t.to_le_bytes());
        }
        bytes[off + 30..off + 34].copy_from_slice(&[91, 92, 93, 94]);
        for (i, p) in [120.0f32, 121.0, 122.0, 123.0].iter().enumerate() {
            bytes[off + 40 + i * 4..off + 44 + i * 4].copy_from_slice(&p.to_le_bytes());
        }

        let h = parse_header(&bytes).unwrap();
        let t = parse_car_telemetry(&bytes, &h).unwrap();
        assert_eq!(t.speed_kph, 320);
        assert!((t.throttle - 0.75).abs() < 1e-6);
        assert!((t.steer + 0.25).abs() < 1e-6);
        assert!((t.brake - 0.10).abs() < 1e-6);
        assert_eq!(t.clutch_pct, 50);
        assert_eq!(t.gear, 4);
        assert_eq!(t.engine_rpm, 11500);
        assert_eq!(t.rev_lights_percent, 88);
        assert_eq!(t.rev_lights_bit_value, 0x1FFF);
        assert_eq!(t.brakes_temp_c, [800, 810, 820, 830]);
        assert_eq!(t.tyres_surface_temp_c, [91, 92, 93, 94]);
        assert_eq!(t.tyres_pressure_kpa, [120.0, 121.0, 122.0, 123.0]);
    }

    #[test]
    fn suggested_gear_decodes_from_trailer_offset() {
        let mut bytes = build_header(PACKET_ID_CAR_TELEMETRY, 0);
        // 22 car blocks + 3-byte trailer (mfdPanelIndex, secondary, suggestedGear).
        bytes.resize(CAR_TELEMETRY_TRAILER_OFFSET + 3, 0);
        let trailer = CAR_TELEMETRY_TRAILER_OFFSET;
        bytes[trailer] = 4; // mfdPanelIndex
        bytes[trailer + 1] = 255; // secondary
        bytes[trailer + 2] = 5i8 as u8; // suggestedGear = 5

        assert_eq!(parse_suggested_gear(&bytes), 5);
    }

    #[test]
    fn suggested_gear_is_zero_when_trailer_truncated() {
        let mut bytes = build_header(PACKET_ID_CAR_TELEMETRY, 0);
        bytes.resize(CAR_TELEMETRY_TRAILER_OFFSET, 0);
        assert_eq!(parse_suggested_gear(&bytes), 0);
    }

    #[test]
    fn truncated_car_telemetry_yields_parse_error() {
        let mut bytes = build_header(PACKET_ID_CAR_TELEMETRY, 5);
        bytes.resize(HEADER_LEN + CAR_TELEMETRY_SIZE, 0); // only 1 car block
        let h = parse_header(&bytes).unwrap();
        let err = parse_car_telemetry(&bytes, &h).unwrap_err();
        assert!(matches!(err, AdapterError::Parse(_)));
    }

    #[test]
    fn motion_decodes_world_position_and_g_forces() {
        let mut bytes = build_header(PACKET_ID_MOTION, 0);
        bytes.resize(HEADER_LEN + 22 * CAR_MOTION_SIZE, 0);
        let off = HEADER_LEN;
        bytes[off..off + 4].copy_from_slice(&100.5f32.to_le_bytes());
        bytes[off + 4..off + 8].copy_from_slice(&5.0f32.to_le_bytes());
        bytes[off + 8..off + 12].copy_from_slice(&(-50.0f32).to_le_bytes());
        bytes[off + 36..off + 40].copy_from_slice(&1.5f32.to_le_bytes()); // g_lat
        bytes[off + 40..off + 44].copy_from_slice(&(-2.0f32).to_le_bytes()); // g_lon
        bytes[off + 44..off + 48].copy_from_slice(&1.0f32.to_le_bytes()); // g_vert

        let h = parse_header(&bytes).unwrap();
        let m = parse_motion(&bytes, &h).unwrap();
        assert_eq!(m.world_x, 100.5);
        assert_eq!(m.world_y, 5.0);
        assert_eq!(m.world_z, -50.0);
        assert_eq!(m.g_lat, 1.5);
        assert_eq!(m.g_lon, -2.0);
        assert_eq!(m.g_vert, 1.0);
    }

    #[test]
    fn car_status_decodes_fuel_and_max_rpm() {
        let mut bytes = build_header(PACKET_ID_CAR_STATUS, 1);
        bytes.resize(HEADER_LEN + 22 * CAR_STATUS_SIZE, 0);
        let off = HEADER_LEN + CAR_STATUS_SIZE;
        bytes[off + 5..off + 9].copy_from_slice(&30.0f32.to_le_bytes()); // fuel in tank kg
        bytes[off + 9..off + 13].copy_from_slice(&110.0f32.to_le_bytes()); // capacity kg
        bytes[off + 17..off + 19].copy_from_slice(&13500u16.to_le_bytes()); // max rpm

        let h = parse_header(&bytes).unwrap();
        let s = parse_car_status(&bytes, &h).unwrap();
        assert_eq!(s.fuel_in_tank_kg, 30.0);
        assert_eq!(s.fuel_capacity_kg, 110.0);
        assert_eq!(s.max_rpm, 13500);
    }

    #[test]
    fn lap_data_decodes_lap_number_and_times() {
        let mut bytes = build_header(PACKET_ID_LAP_DATA, 0);
        bytes.resize(HEADER_LEN + 22 * LAP_DATA_SIZE, 0);
        let off = HEADER_LEN;
        bytes[off..off + 4].copy_from_slice(&82_345u32.to_le_bytes()); // last lap
        bytes[off + 4..off + 8].copy_from_slice(&12_500u32.to_le_bytes()); // current
        bytes[off + 32] = 3; // position
        bytes[off + 33] = 7; // current lap num

        let h = parse_header(&bytes).unwrap();
        let l = parse_lap_data(&bytes, &h).unwrap();
        assert_eq!(l.last_lap_ms, 82_345);
        assert_eq!(l.current_lap_time_ms, 12_500);
        assert_eq!(l.car_position, 3);
        assert_eq!(l.current_lap_num, 7);
    }

    #[test]
    fn wheel_reorder_maps_rl_rr_fl_fr_to_fl_fr_rl_rr() {
        // Input is [RL, RR, FL, FR]; output must be [FL, FR, RL, RR].
        let out = reorder_wheels([10u8, 20, 30, 40]);
        assert_eq!(out, [30, 40, 10, 20]);
    }
}
