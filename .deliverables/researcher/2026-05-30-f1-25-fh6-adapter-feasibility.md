# F1 25 & Forza Horizon 6 Telemetry Adapter Feasibility

Author: researcher · Date: 2026-05-30 · Target: Rust `TelemetryAdapter` trait

---

## 1. F1 25 (Codemasters / EA, May 2025)

### TL;DR
- **Feasibility: green.** Stable, well-documented UDP spec; protocol family is unchanged in shape from F1 23/24.
- **Effort: ~2-3 engineering days** for a clean adapter (parser + UDP listener + frame projector). No production-grade Rust crate covers the 2025 format yet; rolling our own from the official spec is the cleanest path.
- **Blockers: none.** Minor: Motion Ex (slip ratio, wheel forces) is **player-car only**; per-wheel arrays use `RL, RR, FL, FR` ordering (must be reordered for our `fl/fr/rl/rr` shape).

### Protocol details
- **Transport:** UDP, default port **20777** (configurable), little-endian, packed. Header carries `m_packetFormat = 2025`, `m_packetId`, `m_sessionTime`, `m_frameIdentifier`, `m_playerCarIndex` (Data Output from F1 25 v3.pdf, EA Forums).
- **Enabling (cross-platform):** Settings → Telemetry Settings → `UDP Telemetry: On`, set IP, port, send rate (10-60 Hz, 20 Hz recommended), `UDP Format: 2025` (backwards compatible with 2024/2023). PC/PS5/Xbox Series all supported.
- **16 packet IDs** (spec PDF "Packet IDs"):

| ID | Name | Carries (for our frame) |
|---|---|---|
| 0 | Motion | World position (x,y,z), G-forces, yaw/pitch/roll |
| 1 | Session | Track length, weather |
| 2 | Lap Data | Current lap #, current/last lap ms, lap distance |
| 6 | Car Telemetry | Speed (kph), throttle, brake, clutch, steer, gear, RPM, brake temps, tyre surface temps |
| 7 | Car Status | `m_maxRPM`, `m_fuelInTank`, `m_fuelCapacity` |
| 10 | Car Damage | Tyre wear/damage |
| 13 | Motion Ex | **Player only.** Wheel slip ratio[4], slip angle[4], lat/long/vert wheel forces, suspension, local velocity |
| 14 | Time Trial *(new in 25)* | TT-only metadata |
| 15 | Lap Positions *(new in 25)* | Per-lap chart data |

### Breaking changes vs F1 24 / F1 23
- F1 25 supports only the **previous 2 UDP formats** going forward (so 2025, 2024, 2023).
- **New packets:** Time Trial (ID 14), Lap Positions (ID 15). Both optional.
- **Motion Ex grew:** wheel camber, camber gain, vertical wheel force arrays added vs F1 23. Player-only restriction unchanged.
- Per-wheel array ordering remains `RL, RR, FL, FR`.

### Field mapping to `TelemetryFrame`

Reorder per-wheel arrays `[RL,RR,FL,FR] → [FL,FR,RL,RR]` = indices `[2,3,0,1]`.

| Our field | Source | Derivation | Confidence |
|---|---|---|---|
| `speedKph` | Car Telemetry → `m_speed` (u16) | Direct | High |
| `rpm` | Car Telemetry → `m_engineRPM` (u16) | Direct | High |
| `maxRpm` | Car Status → `m_maxRPM` (u16) | Direct, latch on first Car Status | High |
| `gear` | Car Telemetry → `m_gear` (i8; -1=R, 0=N, 1..8) | Direct | High |
| `throttle` | Car Telemetry → `m_throttle` (f32 0..1) | Direct | High |
| `brake` | Car Telemetry → `m_brake` (f32 0..1) | Direct | High |
| `clutch` | Car Telemetry → `m_clutch` (u8 0..100) | / 100 | High |
| `steering` | Car Telemetry → `m_steer` (f32 -1..1) | Direct | High |
| `motion.accelX/Y/Z` | Motion → `m_gForceLateral/Longitudinal/Vertical` (f32 g) | * 9.80665 if frame expects m/s² | High |
| `wheels[*].surfaceTempC` | Car Telemetry → `m_tyresSurfaceTemperature[4]` (u8 °C) | Reorder | High |
| `wheels[*].brakeTempC` | Car Telemetry → `m_brakesTemperature[4]` (u16 °C) | Reorder | High |
| `wheels[*].slipRatio` | Motion Ex → `m_wheelSlipRatio[4]` (f32) | Player only; reorder | High/N-A |
| `wheels[*].slipAngleDeg` | Motion Ex → `m_wheelSlipAngle[4]` (f32 rad) | * 180/π, reorder, player only | High |
| `session.lap` | Lap Data → `m_currentLapNum` (u8) | Direct | High |
| `session.lapTimeMs` | Lap Data → `m_currentLapTimeInMS` (u32) | Direct | High |
| `session.lastLapMs?` | Lap Data → `m_lastLapTimeInMS` (u32; 0=none) | 0 → None | High |
| `position.x/y/z` | Motion → `m_worldPositionX/Y/Z` (f32 m) | Direct | High |
| `fuel.fraction` | Car Status → `m_fuelInTank / m_fuelCapacity` | Compute | High |
| `fuel.capacityL?` | Car Status → `m_fuelCapacity` (f32 **kg, not litres**) | Document unit mismatch; ≈ /0.745 for petrol density | Medium |
| `fuel.usedL?` | Derived `capacity - inTank` (kg) | Same caveat | Medium |
| `timestampMs` | Header → `m_sessionTime` (f32 s) | * 1000, or wall-clock recv_time_ms | High |

### Rust crate options

| Crate | Version | F1 versions | License | Maintenance | Verdict |
|---|---|---|---|---|---|
| `f1-game-packet-parser` | 1.0.5 (May 2025) | 22, 23, 24 (no 25) | MIT | Archived 2025-10-04 | Skip |
| `f1-game-library-models-25` | 0.5.0 (Jun 2025) | F1 25 only | MIT | Author disclaims reliability | Reference only |
| `f1_game_telemetry` | - | 2022 only | - | Old | Skip |
| `f1-telemetry-client` | - | 2020 only | - | Old | Skip |
| `MacManley/f1-25-udp` | n/a | F1 25 | - | C++ for ESP32, untested | Layout reference only |

### Recommended approach (F1 25)
**Hand-roll** parser against the official F1 25 spec PDF. Use `binrw` or `zerocopy` for binary structs (little-endian, `#[repr(C, packed)]`). Listen with blocking `std::net::UdpSocket` on a dedicated thread (datagrams small & frequent at 20-60 Hz). Bind `0.0.0.0:20777` default; expose `bind_addr`. Latch `lastLapMs` only when `m_currentLapNum` changes. Synthesize one `TelemetryFrame` per Car Telemetry packet (highest cadence), backfilling from cached Motion/Motion-Ex/Lap-Data/Car-Status.

### Open questions
- Fuel unit: spec is kg, our frame contract may expect litres. Decide whether to tag units or convert via fixed density.
- G-force vs m/s² unit confirmation for `motion.accel*`.
- Non-player slip is unavailable (Motion Ex is player-only) — hard limit for multi-car analytics.

---

## 2. Forza Horizon 6 (Playground Games / Turn 10, May 2026)

### TL;DR
- **Released 2026-05-19** on Xbox Series X|S and PC; PS5 later in 2026.
- **Feasibility: green.** Data Out carries forward; official 324-byte spec is published. Effort ~1-2 days as an extension of the FH5 "Horizon Dash" layout.
- **Blockers: none for PC/Xbox.** PS5 Data Out availability unknown until that build ships.

### Protocol details
- **Transport:** one-way UDP, configured in *Settings → HUD and Gameplay → UDP Race Telemetry / Data Out*. User picks IP + port. **Avoid ports 5200-5300** (game binds its own socket there).
- **Packet:** single 324-byte fixed format, little-endian, packed. Send rate = game framerate (60-120 Hz).
- **Layout:** FH5 "Horizon Dash" 324-byte layout PLUS three new fields (`CarGroup` u32, `SmashableVelDiff` f32, `SmashableMass` f32) inserted after `NumCylinders` and before `PositionX`. No `TireWear[4]` or `TrackOrdinal` (FM-only).
- Per-wheel arrays: `FL, FR, RL, RR` — already matches our frame ordering.

### Field mapping (offsets approximate; verify against capture before shipping)

| Our field | Source (FH6) | Derivation | Confidence |
|---|---|---|---|
| `speedKph` | `Speed` (f32 m/s) | * 3.6 | High |
| `rpm` | `CurrentEngineRpm` (f32) | Direct | High |
| `maxRpm` | `EngineMaxRpm` (f32) | Direct | High |
| `gear` | `Gear` (u8) | Direct (0=N or R varies by car — capture to verify) | Medium |
| `throttle` | `Accel` (u8 0..255) | / 255 | High |
| `brake` | `Brake` (u8) | / 255 | High |
| `clutch` | `Clutch` (u8) | / 255 | High |
| `steering` | `Steer` (i8 -127..127) | / 127 | High |
| `motion.accel*` | `AccelerationX/Y/Z` (f32 m/s², **car-local**: X=right, Y=up, Z=forward) | Pass through or rotate via yaw/pitch/roll | High raw / Medium interpretation |
| `wheels[*].surfaceTempC` | `TireTempFL/FR/RL/RR` (f32 **Fahrenheit**) | (F-32)*5/9. Single tire temp per wheel, not surface-vs-carcass | High |
| `wheels[*].brakeTempC` | **Not emitted** | None. Gap vs F1. | N/A |
| `wheels[*].slipRatio` | `TireSlipRatio*` (f32 **normalized**) | Forza convention: dimensionless, `|x|>1.0` = loss of grip; **not SAE** | High raw / Medium semantics |
| `wheels[*].slipAngleDeg` | `TireSlipAngle*` (f32 normalized, **not deg/rad**) | No documented conversion to degrees. Either expose raw or omit. | Low |
| `session.lap` | `LapNumber` (u16) | +1 if frame is 1-indexed (Forza is 0-indexed) | High |
| `session.lapTimeMs` | `CurrentLap` (f32 s) | * 1000. 0 in free-roam | High |
| `session.lastLapMs?` | `LastLap` (f32) | * 1000, 0 → None | High |
| `position.x/y/z` | `PositionX/Y/Z` (f32 m world) | Direct | High |
| `fuel.fraction` | `Fuel` (f32 0..1) | Direct | High |
| `fuel.capacityL?` | **Not emitted** | None | N/A |
| `fuel.usedL?` | **Not emitted** | None (can derive synthetic `1 - fuel` fraction) | N/A |
| `timestampMs` | `TimestampMS` (u32, can overflow ~49.7 days) | Use as monotonic; fall back to recv_time_ms on wraparound | High |

### Rust crate options

| Crate | Version | Coverage | License | Maintenance | Verdict |
|---|---|---|---|---|---|
| `0x20F/forza-telemetry` (GitHub, no crates.io) | source-only | Sled 232 / FM Dash 311 / FH 324 / FM23 331 | check `LICENSE` | Active 2026-05 | Closest fit; **needs FH6 variant added** (324-byte path is FH4/FH5 field layout) |
| `csutorasa/go-forza-telemetry` | - | FM7, FM23, FH4, FH5 | check | Active 2024 | Go — reference only |
| `grimsi/ForzaTelemetryReader` | NuGet | FM7, FH4 | - | Stale | .NET — reference only |

**No actively published Rust crate on crates.io exists for Forza Data Out.**

### Recommended approach (FH6)
**Hand-roll** a 324-byte parser. Single `#[repr(C, packed)]` struct, length-check then `bytemuck::from_bytes`. Optionally vendor field-layout constants from `0x20F/forza-telemetry` (verify license) and contribute FH6 variant upstream. Blocking `std::net::UdpSocket` on dedicated thread; async unnecessary at 120 Hz / 324 B. Default port outside 5200-5300; expose as config. Expose a `slip_convention` tag on frames so downstream can't silently average Forza-normalized with SAE slip ratios.

### Open questions
- PS5 Data Out availability — wait-and-see.
- Verify wheel order with a recorded capture.
- Reverse-gear encoding varies by car — capture against several cars before shipping mapping.
- Slip-angle units — no documented degree conversion exists.
- License check on `0x20F/forza-telemetry` before vendoring code or constants.

---

## Cross-title implementation notes

- Both adapters fit `TelemetryAdapter` cleanly as `run(config) -> Stream<TelemetryFrame>` over UDP. No handshake.
- Unit registry: F1=kph, Forza=m/s; F1 fuel=kg, Forza=fraction; tyre temps °C vs °F. Centralize conversions in the adapter — never leak raw units into `TelemetryFrame`.
- Slip-ratio semantics differ fundamentally: F1 emits real SAE slip (player only); Forza emits a normalized loss-of-grip scalar (all wheels). Consider tagging frames with `slip_convention: { Sae, ForzaNormalized }` so analytics never silently average them.
- Player-vs-others: F1 carries 22 cars but slip/forces are player-only; Forza emits only the player. Multi-car support is a F1-only future extension.
