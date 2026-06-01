use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SlipConvention {
    Sim,
    F1,
    ForzaNormalized,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TelemetryFrame {
    pub source: String,
    pub timestamp_ms: u64,
    pub slip_convention: SlipConvention,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub speed_mps: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rpm: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_rpm: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gear: Option<i8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub throttle: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub brake: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clutch: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub steering: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rev_lights_percent: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rev_lights_bit_value: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub suggested_gear: Option<i8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub motion: Option<Motion>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wheels: Option<Wheels>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session: Option<Session>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub position: Option<Position>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fuel: Option<Fuel>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Motion {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub accel_x: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub accel_y: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub accel_z: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vel_x: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vel_y: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vel_z: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub yaw: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pitch: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub roll: Option<f32>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Wheels {
    pub fl: Option<WheelState>,
    pub fr: Option<WheelState>,
    pub rl: Option<WheelState>,
    pub rr: Option<WheelState>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WheelState {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub speed_rps: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slip_ratio: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub surface_temp_c: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub brake_temp_c: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tire_pressure_kpa: Option<f32>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lap: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lap_time_ms: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub best_lap_ms: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_lap_ms: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub position: Option<u8>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Position {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Fuel {
    pub fraction: f32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub capacity_l: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub used_l: Option<f32>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn empty_frame(source: &str, ts: u64) -> TelemetryFrame {
        TelemetryFrame {
            source: source.into(),
            timestamp_ms: ts,
            slip_convention: SlipConvention::Sim,
            speed_mps: None,
            rpm: None,
            max_rpm: None,
            gear: None,
            throttle: None,
            brake: None,
            clutch: None,
            steering: None,
            rev_lights_percent: None,
            rev_lights_bit_value: None,
            suggested_gear: None,
            motion: None,
            wheels: None,
            session: None,
            position: None,
            fuel: None,
        }
    }

    #[test]
    fn round_trip_preserves_full_frame() {
        let frame = TelemetryFrame {
            source: "test".into(),
            timestamp_ms: 1000,
            slip_convention: SlipConvention::F1,
            speed_mps: Some(20.0),
            rpm: Some(3000.0),
            max_rpm: Some(8000.0),
            gear: Some(2),
            throttle: Some(0.5),
            brake: Some(0.0),
            clutch: Some(0.0),
            steering: Some(-0.25),
            rev_lights_percent: Some(75),
            rev_lights_bit_value: Some(0x00FF),
            suggested_gear: Some(3),
            motion: Some(Motion {
                accel_x: Some(0.1),
                accel_y: None,
                accel_z: Some(9.81),
                vel_x: Some(20.0),
                vel_y: None,
                vel_z: None,
                yaw: None,
                pitch: None,
                roll: None,
            }),
            wheels: Some(Wheels {
                fl: Some(WheelState {
                    speed_rps: Some(60.0),
                    slip_ratio: Some(0.01),
                    surface_temp_c: None,
                    brake_temp_c: None,
                    tire_pressure_kpa: None,
                }),
                fr: None,
                rl: None,
                rr: None,
            }),
            session: Some(Session {
                lap: Some(3),
                lap_time_ms: Some(45_000),
                best_lap_ms: Some(60_000),
                last_lap_ms: None,
                position: Some(1),
            }),
            position: Some(Position {
                x: 1.0,
                y: 2.0,
                z: 3.0,
            }),
            fuel: Some(Fuel {
                fraction: 0.5,
                capacity_l: Some(60.0),
                used_l: Some(30.0),
            }),
        };
        let json = serde_json::to_string(&frame).expect("serialize");
        let back: TelemetryFrame = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(frame, back);
    }

    #[test]
    fn round_trip_preserves_minimal_frame_and_omits_optionals() {
        let frame = empty_frame("min", 0);
        let json = serde_json::to_string(&frame).expect("serialize");
        assert_eq!(
            json,
            r#"{"source":"min","timestampMs":0,"slipConvention":"sim"}"#
        );
        let back: TelemetryFrame = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(frame, back);
    }

    #[test]
    fn gear_round_trips_neutral_and_reverse() {
        for gear in [-1i8, 0, 1, 6] {
            let mut frame = empty_frame("g", 0);
            frame.gear = Some(gear);
            let json = serde_json::to_string(&frame).unwrap();
            let back: TelemetryFrame = serde_json::from_str(&json).unwrap();
            assert_eq!(back.gear, Some(gear));
        }
    }

    #[test]
    fn camel_case_wire_format_is_stable() {
        let frame = TelemetryFrame {
            source: "wire".into(),
            timestamp_ms: 42,
            slip_convention: SlipConvention::ForzaNormalized,
            speed_mps: Some(10.0),
            rpm: None,
            max_rpm: None,
            gear: Some(-1),
            throttle: None,
            brake: None,
            clutch: None,
            steering: None,
            rev_lights_percent: None,
            rev_lights_bit_value: None,
            suggested_gear: None,
            motion: None,
            wheels: None,
            session: Some(Session {
                lap: Some(1),
                lap_time_ms: None,
                best_lap_ms: None,
                last_lap_ms: Some(58_500),
                position: None,
            }),
            position: None,
            fuel: Some(Fuel {
                fraction: 0.25,
                capacity_l: None,
                used_l: None,
            }),
        };
        let json = serde_json::to_string(&frame).unwrap();
        assert_eq!(
            json,
            r#"{"source":"wire","timestampMs":42,"slipConvention":"forzaNormalized","speedMps":10.0,"gear":-1,"session":{"lap":1,"lastLapMs":58500},"fuel":{"fraction":0.25}}"#
        );
    }

    #[test]
    fn suggested_gear_zero_is_distinct_from_none_on_wire() {
        // `Some(0)` is the F1 "no suggestion" sentinel; it MUST round-trip as
        // an explicit `"suggestedGear":0` so downstream consumers can tell it
        // apart from `None` (the field simply being absent on this source).
        let mut frame_some_zero = empty_frame("sg", 0);
        frame_some_zero.suggested_gear = Some(0);
        let json_some_zero = serde_json::to_string(&frame_some_zero).unwrap();
        assert!(
            json_some_zero.contains(r#""suggestedGear":0"#),
            "Some(0) must serialize as suggestedGear:0; got {json_some_zero}"
        );

        let frame_none = empty_frame("sg", 0);
        let json_none = serde_json::to_string(&frame_none).unwrap();
        assert!(
            !json_none.contains("suggestedGear"),
            "None must omit the key entirely; got {json_none}"
        );

        let back: TelemetryFrame = serde_json::from_str(&json_some_zero).unwrap();
        assert_eq!(back.suggested_gear, Some(0));
    }

    #[test]
    fn wheels_object_preserves_corner_keys_when_some_are_missing() {
        let wheels = Wheels {
            fl: Some(WheelState {
                speed_rps: Some(50.0),
                slip_ratio: None,
                surface_temp_c: None,
                brake_temp_c: None,
                tire_pressure_kpa: None,
            }),
            fr: None,
            rl: None,
            rr: None,
        };
        let json = serde_json::to_string(&wheels).unwrap();
        assert_eq!(
            json,
            r#"{"fl":{"speedRps":50.0},"fr":null,"rl":null,"rr":null}"#
        );
        let back: Wheels = serde_json::from_str(&json).unwrap();
        assert_eq!(back, wheels);
    }
}
