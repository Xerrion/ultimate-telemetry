//! Smoke test: real UDP socket roundtrip through `F125Adapter`.
//!
//! Probes for a free port, drops the probe, binds the adapter on the same
//! port, then sends a canned CarTelemetry datagram from a sender socket and
//! asserts that exactly one frame surfaces with the expected fields. A small
//! probe-drop / bind race exists on Windows; the deadline absorbs it.

use std::time::Duration;

use futures::StreamExt;
use telemetry_core::{SlipConvention, TelemetryAdapter};
use telemetry_f1_25::F125Adapter;
use tokio::net::UdpSocket;
use tokio_util::sync::CancellationToken;

const HEADER_LEN: usize = 29;
const CAR_TELEMETRY_SIZE: usize = 60;
const PACKET_ID_CAR_TELEMETRY: u8 = 6;

fn telemetry_datagram(player_idx: u8) -> Vec<u8> {
    let mut bytes = vec![0u8; HEADER_LEN + 22 * CAR_TELEMETRY_SIZE];
    bytes[0..2].copy_from_slice(&2025u16.to_le_bytes());
    bytes[6] = PACKET_ID_CAR_TELEMETRY;
    bytes[27] = player_idx;
    let off = HEADER_LEN + (player_idx as usize) * CAR_TELEMETRY_SIZE;
    bytes[off..off + 2].copy_from_slice(&250u16.to_le_bytes()); // 250 kph
    bytes[off + 2..off + 6].copy_from_slice(&0.6f32.to_le_bytes()); // throttle
    bytes[off + 6..off + 10].copy_from_slice(&0.0f32.to_le_bytes()); // steer
    bytes[off + 10..off + 14].copy_from_slice(&0.0f32.to_le_bytes()); // brake
    bytes[off + 14] = 0; // clutch
    bytes[off + 15] = 6i8 as u8; // gear
    bytes[off + 16..off + 18].copy_from_slice(&10_500u16.to_le_bytes()); // rpm
    bytes
}

async fn pick_free_port() -> u16 {
    let probe = UdpSocket::bind("127.0.0.1:0").await.expect("probe bind");
    probe.local_addr().expect("probe addr").port()
}

#[tokio::test]
async fn loopback_yields_one_frame_then_cancels_cleanly() {
    let port = pick_free_port().await;
    let mut adapter = F125Adapter::new(port);
    let cancel = CancellationToken::new();
    let mut stream = adapter.start(cancel.clone()).await.expect("start adapter");

    let sender = UdpSocket::bind("127.0.0.1:0").await.expect("sender bind");
    sender
        .send_to(&telemetry_datagram(0), ("127.0.0.1", port))
        .await
        .expect("send");

    let frame = tokio::time::timeout(Duration::from_secs(2), stream.next())
        .await
        .expect("frame deadline")
        .expect("stream ended")
        .expect("adapter error");
    assert_eq!(frame.source, "f1-25");
    assert_eq!(frame.slip_convention, SlipConvention::F1);
    assert_eq!(frame.gear, Some(6));
    assert_eq!(frame.rpm, Some(10_500.0));

    cancel.cancel();
    let drained = tokio::time::timeout(Duration::from_secs(2), async {
        while stream.next().await.is_some() {}
    })
    .await;
    assert!(drained.is_ok(), "stream did not terminate after cancel");

    // After cancel, the original port must be re-bindable.
    let rebind_deadline = std::time::Instant::now() + Duration::from_secs(2);
    let mut rebound = None;
    while std::time::Instant::now() < rebind_deadline {
        match UdpSocket::bind(("127.0.0.1", port)).await {
            Ok(s) => {
                rebound = Some(s);
                break;
            }
            Err(_) => tokio::time::sleep(Duration::from_millis(25)).await,
        }
    }
    assert!(rebound.is_some(), "port {port} not freed after cancel");
}
