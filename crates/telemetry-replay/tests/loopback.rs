//! Loopback for `ReplayAdapter`: build a temp NDJSON file, run the adapter,
//! assert frames + pacing + failure handling. Uses tokio's paused clock so
//! the tests do not consume real time.

use std::io::Write;
use std::path::PathBuf;
use std::time::Duration;

use futures::StreamExt;
use telemetry_core::{SlipConvention, TelemetryAdapter, TelemetryFrame};
use telemetry_replay::{ReplayAdapter, REPLAY_SCHEMA_VERSION};
use tempfile::NamedTempFile;
use tokio_util::sync::CancellationToken;

fn header_line() -> String {
    serde_json::json!({
        "kind": "header",
        "schemaVersion": REPLAY_SCHEMA_VERSION,
        "recordingId": "00000000-0000-4000-8000-000000000000",
        "recordedAt": "2026-05-30T14:22:08.000Z",
        "app": {"name": "ultimate-telemetry", "version": "0.4.0"},
        "adapter": {"kind": "sim", "udpPort": 0, "options": {}},
        "slipConvention": "sim",
        "source": "sim",
    })
    .to_string()
}

fn empty_frame(ts_ms: u64, speed: f32) -> TelemetryFrame {
    TelemetryFrame {
        source: "sim".into(),
        timestamp_ms: ts_ms,
        slip_convention: SlipConvention::Sim,
        speed_mps: Some(speed),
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

fn frame_line(recorded_at: &str, frame: &TelemetryFrame) -> String {
    serde_json::json!({
        "kind": "frame",
        "recordedAt": recorded_at,
        "frame": frame,
    })
    .to_string()
}

/// Persist the given lines as `\n`-joined NDJSON. Returns the temp-file
/// handle so the caller controls when it drops (Windows deletes the file
/// on drop, which would yank it out from under the still-open adapter).
fn write_ndjson(lines: &[String]) -> (NamedTempFile, PathBuf) {
    let mut f = NamedTempFile::new().expect("temp file");
    for l in lines {
        writeln!(f, "{l}").expect("write line");
    }
    f.flush().expect("flush");
    let path = f.path().to_path_buf();
    (f, path)
}

/// Write verbatim bytes (no trailing newline injection). Used by tests
/// that need to construct crash-truncated files where the last record is
/// missing its terminator.
fn write_raw(bytes: &[u8]) -> (NamedTempFile, PathBuf) {
    let mut f = NamedTempFile::new().expect("temp file");
    f.write_all(bytes).expect("write bytes");
    f.flush().expect("flush");
    let path = f.path().to_path_buf();
    (f, path)
}

#[tokio::test(start_paused = true)]
async fn replay_emits_three_frames_in_order_with_correct_cadence() {
    let f1 = empty_frame(1_000, 10.0);
    let f2 = empty_frame(1_100, 20.0);
    let f3 = empty_frame(1_350, 30.0);
    let (_keep, path) = write_ndjson(&[
        header_line(),
        frame_line("2026-05-30T14:22:08.500Z", &f1),
        // +100 ms vs the previous frame
        frame_line("2026-05-30T14:22:08.600Z", &f2),
        // +250 ms vs the previous frame
        frame_line("2026-05-30T14:22:08.850Z", &f3),
    ]);

    let mut adapter = ReplayAdapter::new(path);
    let cancel = CancellationToken::new();
    let mut stream = adapter.start(cancel.clone()).await.expect("start");

    let anchor = tokio::time::Instant::now();
    let got1 = stream.next().await.unwrap().expect("frame 1");
    let at1 = anchor.elapsed();
    let got2 = stream.next().await.unwrap().expect("frame 2");
    let at2 = anchor.elapsed();
    let got3 = stream.next().await.unwrap().expect("frame 3");
    let at3 = anchor.elapsed();

    assert_eq!(got1.speed_mps, Some(10.0));
    assert_eq!(got2.speed_mps, Some(20.0));
    assert_eq!(got3.speed_mps, Some(30.0));

    // First frame is emitted immediately (no prior recordedAt to pace from).
    assert!(
        at1 < Duration::from_millis(10),
        "first frame should not sleep, got {:?}",
        at1
    );
    // Second frame paced by the 100 ms delta.
    assert!(
        at2 >= Duration::from_millis(100) && at2 < Duration::from_millis(150),
        "second frame timing off: {:?}",
        at2
    );
    // Third frame paced by an additional 250 ms.
    assert!(
        at3 >= Duration::from_millis(350) && at3 < Duration::from_millis(450),
        "third frame timing off: {:?}",
        at3
    );

    // EOF after the last frame: stream completes.
    assert!(stream.next().await.is_none());
}

#[tokio::test(start_paused = true)]
async fn replay_clamps_long_gap_to_max_inter_frame_gap() {
    let f1 = empty_frame(1_000, 10.0);
    let f2 = empty_frame(2_000, 20.0);
    let (_keep, path) = write_ndjson(&[
        header_line(),
        frame_line("2026-05-30T14:22:08.000Z", &f1),
        // One full hour later in the recording. Replay must clamp to 5 s.
        frame_line("2026-05-30T15:22:08.000Z", &f2),
    ]);

    let mut adapter = ReplayAdapter::new(path);
    let mut stream = adapter
        .start(CancellationToken::new())
        .await
        .expect("start");

    let anchor = tokio::time::Instant::now();
    let _ = stream.next().await.unwrap().expect("frame 1");
    let _ = stream.next().await.unwrap().expect("frame 2");
    let elapsed = anchor.elapsed();
    assert!(
        elapsed >= Duration::from_secs(5) && elapsed < Duration::from_secs(6),
        "gap not clamped to MAX_INTER_FRAME_GAP, elapsed={:?}",
        elapsed
    );
}

#[tokio::test]
async fn replay_rejects_unparseable_header_at_start() {
    let (_keep, path) = write_ndjson(&["this is not json".to_string()]);
    let mut adapter = ReplayAdapter::new(path);
    let result = adapter.start(CancellationToken::new()).await;
    let err = match result {
        Ok(_) => panic!("expected header parse failure, got Ok"),
        Err(e) => e,
    };
    assert!(
        err.to_string().contains("replay header parse"),
        "unexpected error: {err}"
    );
}

#[tokio::test(start_paused = true)]
async fn replay_yields_parse_error_then_ends_on_malformed_mid_file_line() {
    let f1 = empty_frame(1_000, 10.0);
    let (_keep, path) = write_ndjson(&[
        header_line(),
        frame_line("2026-05-30T14:22:08.000Z", &f1),
        "{not valid json".to_string(),
    ]);

    let mut adapter = ReplayAdapter::new(path);
    let mut stream = adapter
        .start(CancellationToken::new())
        .await
        .expect("start");

    let _ok = stream.next().await.unwrap().expect("first frame ok");
    let err = stream
        .next()
        .await
        .expect("expected a Parse error item")
        .expect_err("must be Err");
    assert!(
        err.to_string().contains("replay record"),
        "wrong error variant: {err}"
    );
    // Stream ends after the parse-error item.
    assert!(stream.next().await.is_none());
}

#[tokio::test(start_paused = true)]
async fn replay_honours_cancellation_mid_sleep() {
    let f1 = empty_frame(1_000, 10.0);
    let f2 = empty_frame(2_000, 20.0);
    let (_keep, path) = write_ndjson(&[
        header_line(),
        frame_line("2026-05-30T14:22:08.000Z", &f1),
        // 2 s delta; we will cancel partway through the sleep.
        frame_line("2026-05-30T14:22:10.000Z", &f2),
    ]);

    let mut adapter = ReplayAdapter::new(path);
    let cancel = CancellationToken::new();
    let mut stream = adapter.start(cancel.clone()).await.expect("start");
    let _ = stream.next().await.unwrap().expect("frame 1");

    // Advance virtual time partway into the 2 s gap, then cancel.
    tokio::time::sleep(Duration::from_millis(500)).await;
    cancel.cancel();

    // Stream must terminate cleanly without yielding the second frame; the
    // outer timeout pins "terminates" so a hung select would fail loudly.
    let terminated = tokio::time::timeout(Duration::from_secs(5), async {
        while stream.next().await.is_some() {}
    })
    .await;
    assert!(terminated.is_ok(), "stream did not terminate after cancel");
}

#[tokio::test(start_paused = true)]
async fn replay_skips_trailing_partial_line() {
    // Crash-truncated file: two complete frame lines, then a third line
    // whose JSON object stops mid-write and has no terminating newline.
    // ADR contract says the reader tolerates the partial trailing line
    // and ends the stream cleanly without yielding a parse error.
    let f1 = empty_frame(1_000, 10.0);
    let f2 = empty_frame(1_100, 20.0);
    let mut body = String::new();
    body.push_str(&header_line());
    body.push('\n');
    body.push_str(&frame_line("2026-05-30T14:22:08.000Z", &f1));
    body.push('\n');
    body.push_str(&frame_line("2026-05-30T14:22:08.100Z", &f2));
    body.push('\n');
    // Valid JSON prefix, no closing brace, no newline.
    body.push_str(r#"{"kind":"frame","recordedAt":"2026-05-30T14:22:08.200Z","frame":{"sou"#);

    let (_keep, path) = write_raw(body.as_bytes());
    let mut adapter = ReplayAdapter::new(path);
    let mut stream = adapter
        .start(CancellationToken::new())
        .await
        .expect("start");

    let g1 = stream.next().await.unwrap().expect("frame 1");
    let g2 = stream.next().await.unwrap().expect("frame 2");
    assert_eq!(g1.speed_mps, Some(10.0));
    assert_eq!(g2.speed_mps, Some(20.0));
    // No error item: trailing partial is swallowed silently.
    assert!(
        stream.next().await.is_none(),
        "trailing partial line must not yield a parse error"
    );
}

#[tokio::test]
async fn replay_rejects_schema_mismatch_at_start() {
    let bad_header = serde_json::json!({
        "kind": "header",
        "schemaVersion": 999,
        "recordingId": "00000000-0000-4000-8000-000000000000",
        "recordedAt": "2026-05-30T14:22:08.000Z",
        "app": {"name": "ultimate-telemetry", "version": "0.4.0"},
        "adapter": {"kind": "sim", "udpPort": 0, "options": {}},
        "slipConvention": "sim",
        "source": "sim",
    })
    .to_string();
    let (_keep, path) = write_ndjson(&[bad_header]);

    let mut adapter = ReplayAdapter::new(path);
    let result = adapter.start(CancellationToken::new()).await;
    let err = match result {
        Ok(_) => panic!("expected schema mismatch failure, got Ok"),
        Err(e) => e,
    };
    let msg = err.to_string();
    assert!(
        msg.contains("schema mismatch"),
        "expected schema-mismatch error, got: {msg}"
    );
    assert!(
        matches!(err, telemetry_core::AdapterError::Other(_)),
        "schema mismatch must surface as AdapterError::Other, got: {err:?}"
    );
}

#[tokio::test(start_paused = true)]
async fn replay_rejects_mid_stream_header() {
    let f1 = empty_frame(1_000, 10.0);
    let (_keep, path) = write_ndjson(&[
        header_line(),
        frame_line("2026-05-30T14:22:08.000Z", &f1),
        header_line(),
    ]);

    let mut adapter = ReplayAdapter::new(path);
    let mut stream = adapter
        .start(CancellationToken::new())
        .await
        .expect("start");

    let _ = stream.next().await.unwrap().expect("first frame");
    let err = stream
        .next()
        .await
        .expect("expected a Parse error item")
        .expect_err("must be Err");
    assert!(
        err.to_string().contains("unexpected header"),
        "wrong error message: {err}"
    );
    assert!(
        matches!(err, telemetry_core::AdapterError::Parse(_)),
        "mid-stream header must surface as AdapterError::Parse, got: {err:?}"
    );
    assert!(
        stream.next().await.is_none(),
        "stream must end after the parse-error item"
    );
}
