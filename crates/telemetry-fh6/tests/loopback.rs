//! Smoke test: real UDP socket roundtrip through `Fh6Adapter`.
//!
//! Probes for a free port, drops the probe, binds the adapter on the same
//! port, then sends a canned FH6 datagram from a sender socket and asserts
//! one frame surfaces. A small probe-drop / bind race exists on Windows;
//! the deadline absorbs it.

use std::time::Duration;

use futures::StreamExt;
use telemetry_core::{SlipConvention, TelemetryAdapter};
use telemetry_fh6::Fh6Adapter;
use tokio::net::UdpSocket;
use tokio_util::sync::CancellationToken;

const FH6_PACKET_LEN: usize = 324;

fn fh6_datagram() -> Vec<u8> {
    let mut b = vec![0u8; FH6_PACKET_LEN];
    // Sled (0..232) offsets unchanged from FH5; FH6 dash starts at 244 after
    // the 12-byte CarGroup/SmashableVelDiff/SmashableMass insert at 232..244.
    b[16..20].copy_from_slice(&8000.0f32.to_le_bytes()); // rpm
    b[256..260].copy_from_slice(&55.0f32.to_le_bytes()); // speed m/s
    b[268..272].copy_from_slice(&212.0f32.to_le_bytes()); // FL tire 100 °C
    b[272..276].copy_from_slice(&212.0f32.to_le_bytes());
    b[276..280].copy_from_slice(&212.0f32.to_le_bytes());
    b[280..284].copy_from_slice(&212.0f32.to_le_bytes());
    b[288..292].copy_from_slice(&0.5f32.to_le_bytes()); // fuel
    b[312..314].copy_from_slice(&0u16.to_le_bytes()); // lap 0 -> surfaces as 1
    b[315] = 255; // throttle
    b[319] = 4i8 as u8; // gear
    b
}

async fn pick_free_port() -> u16 {
    let probe = UdpSocket::bind("127.0.0.1:0").await.expect("probe bind");
    probe.local_addr().expect("probe addr").port()
}

#[tokio::test]
async fn loopback_yields_one_frame_then_cancels_cleanly() {
    let port = pick_free_port().await;
    let mut adapter = Fh6Adapter::new(port);
    let cancel = CancellationToken::new();
    let mut stream = adapter.start(cancel.clone()).await.expect("start adapter");

    let sender = UdpSocket::bind("127.0.0.1:0").await.expect("sender bind");
    sender
        .send_to(&fh6_datagram(), ("127.0.0.1", port))
        .await
        .expect("send");

    let frame = tokio::time::timeout(Duration::from_secs(2), stream.next())
        .await
        .expect("frame deadline")
        .expect("stream ended")
        .expect("adapter error");
    assert_eq!(frame.source, "fh6");
    assert_eq!(frame.slip_convention, SlipConvention::ForzaNormalized);
    assert_eq!(frame.gear, Some(4));
    assert_eq!(frame.rpm, Some(8000.0));
    assert_eq!(frame.session.unwrap().lap, Some(1));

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
