use std::path::{Path, PathBuf};
use std::sync::RwLock;

use serde::{Deserialize, Serialize};
use thiserror::Error;

pub const DASHBOARD_LAYOUT_SCHEMA_VERSION: u32 = 3;
pub const DASHBOARD_LAYOUT_FILE_NAME: &str = "dashboard.json";
/// Width of the bento grid in column units. Cells satisfy
/// `1 <= col` and `col + col_span - 1 <= DASHBOARD_GRID_COLUMNS`.
/// The backend treats this as opaque storage and does not enforce the
/// bound; the frontend is the validator. The constant is exported so the
/// frontend and any downstream tooling read the same source of truth.
// `allow(dead_code)`: the binary crate has no Rust-side consumer for this
// value (validation lives in the frontend), but it is intentionally `pub`
// so a future server-side validator or migration tool can mirror it
// without re-introducing a magic number. Removing the constant would force
// callers to hardcode `24`, defeating the source-of-truth intent.
#[allow(dead_code)]
pub const DASHBOARD_GRID_COLUMNS: u32 = 24;
const DASHBOARD_LAYOUT_TMP_SUFFIX: &str = ".tmp";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LayoutCell {
    pub id: String,
    // Per-cell widget type id (matches frontend `WidgetDefinition.id`). The
    // wire key is the unqualified `type` so the frontend `WidgetCell.type`
    // round-trips without an adapter layer.
    #[serde(rename = "type")]
    pub widget_type: String,
    // Bento-grid placement. 1-indexed. `col + col_span - 1 <= DASHBOARD_GRID_COLUMNS`.
    // The backend treats these as opaque storage; the frontend validates.
    pub col: u32,
    pub row: u32,
    pub col_span: u32,
    pub row_span: u32,
    // Per-widget configuration payload. Opaque to Rust - the frontend owns
    // the per-widget schema and validation. Stored as a JSON value so it
    // round-trips through the file untouched.
    pub config: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DashboardLayoutSchema {
    // `version` in Rust, `schemaVersion` on the wire (camelCase). Renamed
    // to `version` here so the field reads naturally in code while keeping
    // the wire format aligned with `settings.json`'s `schemaVersion`.
    #[serde(rename = "schemaVersion")]
    pub version: u32,
    pub cells: Vec<LayoutCell>,
}

impl DashboardLayoutSchema {
    /// First-run / post-reset baseline. Empty `cells` is intentional: the
    /// frontend seeds `DEFAULT_LAYOUT` from `web/src/lib/widgets/default-layout.ts`
    /// when it observes an empty load. Keeping default-layout knowledge on the
    /// frontend avoids duplicating the widget catalog in Rust.
    pub fn empty() -> Self {
        Self {
            version: DASHBOARD_LAYOUT_SCHEMA_VERSION,
            cells: Vec::new(),
        }
    }
}

impl Default for DashboardLayoutSchema {
    fn default() -> Self {
        Self::empty()
    }
}

#[derive(Debug, Error)]
pub enum DashboardLayoutError {
    #[error("io error at {path}: {source}", path = .path.display())]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("parse error: {0}")]
    Parse(#[from] serde_json::Error),
}

pub struct DashboardLayoutService {
    path: PathBuf,
    state: RwLock<DashboardLayoutSchema>,
}

impl DashboardLayoutService {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            state: RwLock::new(DashboardLayoutSchema::empty()),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn current(&self) -> DashboardLayoutSchema {
        self.state
            .read()
            .expect("dashboard layout lock poisoned")
            .clone()
    }

    pub fn load(&self) -> Result<DashboardLayoutSchema, DashboardLayoutError> {
        // Mirrors `SettingsService::load`: hard-reset-with-`.vN.bak` on
        // schema mismatch. Pre-1.0 policy - we do not bolt structural
        // migrations onto a layout file whose shape is still in flux.
        let layout = match std::fs::read(&self.path) {
            Ok(bytes) => match serde_json::from_slice::<DashboardLayoutSchema>(&bytes) {
                Ok(parsed) if parsed.version == DASHBOARD_LAYOUT_SCHEMA_VERSION => parsed,
                Ok(parsed) => self.reset_with_backup(parsed.version)?,
                // Parse failure on a non-empty file most plausibly means a
                // prior-version on-disk shape that the current schema cannot
                // structurally accept (e.g. the v2 -> v3 rework removed
                // `rows` from the schema root, so a v2 file fails structural
                // parsing even though its `schemaVersion: 2` is still readable).
                // Try a loose `Value` parse to recover `schemaVersion` for an
                // honest backup suffix; if even that fails, fall back to the
                // current version so the bytes are still preserved.
                Err(_) => {
                    let found_version = serde_json::from_slice::<serde_json::Value>(&bytes)
                        .ok()
                        .and_then(|v| v.get("schemaVersion").and_then(|s| s.as_u64()))
                        .and_then(|n| u32::try_from(n).ok())
                        .unwrap_or(DASHBOARD_LAYOUT_SCHEMA_VERSION);
                    self.reset_with_backup(found_version)?
                }
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                // First launch: write the empty baseline so subsequent loads
                // hit the `Ok(parsed)` path and the file is discoverable for
                // manual inspection.
                let defaults = DashboardLayoutSchema::empty();
                write_atomic(&self.path, &defaults)?;
                defaults
            }
            Err(e) => {
                return Err(DashboardLayoutError::Io {
                    path: self.path.clone(),
                    source: e,
                })
            }
        };

        *self.state.write().expect("dashboard layout lock poisoned") = layout.clone();
        Ok(layout)
    }

    pub fn save(&self, next: &DashboardLayoutSchema) -> Result<(), DashboardLayoutError> {
        write_atomic(&self.path, next)?;
        *self.state.write().expect("dashboard layout lock poisoned") = next.clone();
        Ok(())
    }

    fn reset_with_backup(
        &self,
        found_version: u32,
    ) -> Result<DashboardLayoutSchema, DashboardLayoutError> {
        let backup = backup_path(&self.path, found_version);
        tracing::warn!(
            found = found_version,
            expected = DASHBOARD_LAYOUT_SCHEMA_VERSION,
            path = %self.path.display(),
            backup = %backup.display(),
            "dashboard layout schema mismatch; preserving file as backup and writing empty layout"
        );
        // Clobber any pre-existing `.vN.bak`: a second mismatch on the same
        // version means the user has not engaged with the prior backup, and
        // preserving stale copies would mask the current corruption.
        std::fs::rename(&self.path, &backup).map_err(|e| DashboardLayoutError::Io {
            path: backup.clone(),
            source: e,
        })?;
        let defaults = DashboardLayoutSchema::empty();
        write_atomic(&self.path, &defaults)?;
        Ok(defaults)
    }
}

fn write_atomic(path: &Path, layout: &DashboardLayoutSchema) -> Result<(), DashboardLayoutError> {
    let bytes = serde_json::to_vec_pretty(layout)?;
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|e| DashboardLayoutError::Io {
                path: parent.to_path_buf(),
                source: e,
            })?;
        }
    }
    let tmp = tmp_path(path);
    std::fs::write(&tmp, &bytes).map_err(|e| DashboardLayoutError::Io {
        path: tmp.clone(),
        source: e,
    })?;
    std::fs::rename(&tmp, path).map_err(|e| DashboardLayoutError::Io {
        path: path.to_path_buf(),
        source: e,
    })?;
    Ok(())
}

fn tmp_path(path: &Path) -> PathBuf {
    let mut buf = path.as_os_str().to_owned();
    buf.push(DASHBOARD_LAYOUT_TMP_SUFFIX);
    PathBuf::from(buf)
}

fn backup_path(path: &Path, found_version: u32) -> PathBuf {
    let mut buf = path.as_os_str().to_owned();
    buf.push(format!(".v{found_version}.bak"));
    PathBuf::from(buf)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tempfile::tempdir;

    fn layout_file(dir: &Path) -> PathBuf {
        dir.join(DASHBOARD_LAYOUT_FILE_NAME)
    }

    fn sample_cell() -> LayoutCell {
        LayoutCell {
            id: "cell-1".into(),
            widget_type: "speed".into(),
            col: 1,
            row: 1,
            col_span: 4,
            row_span: 2,
            config: json!({ "unit": "kmh" }),
        }
    }

    #[test]
    fn roundtrip_serializes_to_camel_case_and_type_rename() {
        let layout = DashboardLayoutSchema {
            version: DASHBOARD_LAYOUT_SCHEMA_VERSION,
            cells: vec![sample_cell()],
        };
        let json = serde_json::to_string(&layout).unwrap();
        // schemaVersion (renamed from `version`), cells, then per-cell fields
        // with `type` (not `widgetType`) and camelCase span fields.
        assert!(json.contains("\"schemaVersion\":3"), "got: {json}");
        assert!(json.contains("\"cells\":"), "got: {json}");
        assert!(json.contains("\"id\":\"cell-1\""), "got: {json}");
        assert!(json.contains("\"type\":\"speed\""), "got: {json}");
        assert!(json.contains("\"col\":1"), "got: {json}");
        assert!(json.contains("\"row\":1"), "got: {json}");
        assert!(json.contains("\"colSpan\":4"), "got: {json}");
        assert!(json.contains("\"rowSpan\":2"), "got: {json}");
        assert!(json.contains("\"config\":{"), "got: {json}");
        // Guard: no Rust-style snake_case leaked, no raw `version`, no v2
        // fields, no leftover v2 row wrapper.
        for snake in ["widget_type", "col_span", "row_span"] {
            assert!(!json.contains(snake), "snake_case leaked ({snake}): {json}");
        }
        assert!(
            !json.contains("\"version\":"),
            "raw `version` leaked: {json}"
        );
        for v2_field in ["\"weight\"", "\"height\"", "\"rows\":"] {
            assert!(
                !json.contains(v2_field),
                "v2 field {v2_field} leaked into v3 wire: {json}"
            );
        }
    }

    #[test]
    fn load_missing_file_returns_empty_v3_layout() {
        let dir = tempdir().unwrap();
        let path = layout_file(dir.path());
        assert!(!path.exists());

        let svc = DashboardLayoutService::new(path.clone());
        let loaded = svc.load().expect("load");

        assert_eq!(loaded, DashboardLayoutSchema::empty());
        assert_eq!(loaded.version, DASHBOARD_LAYOUT_SCHEMA_VERSION);
        assert_eq!(loaded.version, 3);
        assert!(loaded.cells.is_empty());
        assert!(path.exists(), "load must seed the file on first run");
    }

    #[test]
    fn save_then_load_roundtrip_preserves_cells() {
        let dir = tempdir().unwrap();
        let path = layout_file(dir.path());
        let svc = DashboardLayoutService::new(path.clone());

        let custom = DashboardLayoutSchema {
            version: DASHBOARD_LAYOUT_SCHEMA_VERSION,
            cells: vec![
                sample_cell(),
                LayoutCell {
                    id: "cell-2".into(),
                    widget_type: "rpm".into(),
                    col: 5,
                    row: 1,
                    col_span: 8,
                    row_span: 3,
                    config: json!({}),
                },
                LayoutCell {
                    id: "cell-3".into(),
                    widget_type: "gear".into(),
                    col: 13,
                    row: 4,
                    col_span: 12,
                    row_span: 2,
                    config: json!({ "compact": true, "labels": ["a", "b"] }),
                },
            ],
        };
        svc.save(&custom).expect("save");

        let svc2 = DashboardLayoutService::new(path);
        let loaded = svc2.load().expect("load");
        assert_eq!(loaded, custom);
    }

    #[test]
    fn load_v1_file_is_backed_up_and_replaced_with_empty_v3() {
        // A v1 file uses an early grid shape (`cells: [{col, row, colSpan,
        // rowSpan, ...}]`). Structurally the field names happen to overlap
        // with v3 but it reports `schemaVersion: 1`, so it goes through the
        // version-mismatch arm and is preserved as `.v1.bak`.
        let dir = tempdir().unwrap();
        let path = layout_file(dir.path());
        let v1_contents = r#"{"schemaVersion":1,"cells":[{"id":"abc","type":"speed","col":1,"row":1,"colSpan":4,"rowSpan":3,"config":{}}]}"#;
        std::fs::write(&path, v1_contents).unwrap();

        let svc = DashboardLayoutService::new(path.clone());
        let loaded = svc.load().expect("load");

        assert_eq!(loaded, DashboardLayoutSchema::empty());
        assert_eq!(loaded.version, 3);

        let backup = backup_path(&path, 1);
        assert!(
            backup.exists(),
            "v1 file must be preserved as `.v1.bak`, missing at {}",
            backup.display()
        );
        assert_eq!(
            std::fs::read_to_string(&backup).unwrap(),
            v1_contents,
            "backup must be byte-identical to the original v1 file"
        );

        let on_disk: DashboardLayoutSchema = serde_json::from_slice(&std::fs::read(&path).unwrap())
            .expect("v3 replacement must deserialize");
        assert_eq!(on_disk, DashboardLayoutSchema::empty());
        assert_eq!(on_disk.version, 3);
    }

    #[test]
    fn load_v2_file_is_backed_up_and_replaced_with_empty_v3() {
        // A v2 file uses the flex-row shape (`rows: [{id, cells: [...]}]`)
        // with `weight` on cells. Structural parsing fails (no `cells` at
        // the root, has `rows` instead) so we land in the loose-Value reparse
        // arm, recover `schemaVersion: 2`, and preserve as `.v2.bak`.
        let dir = tempdir().unwrap();
        let path = layout_file(dir.path());
        let v2_contents = r#"{"schemaVersion":2,"rows":[{"id":"r","cells":[{"id":"c","type":"speed","weight":1.0,"config":{}}]}]}"#;
        std::fs::write(&path, v2_contents).unwrap();

        let svc = DashboardLayoutService::new(path.clone());
        let loaded = svc.load().expect("load");

        assert_eq!(loaded, DashboardLayoutSchema::empty());
        assert_eq!(loaded.version, 3);

        let backup = backup_path(&path, 2);
        assert!(
            backup.exists(),
            "v2 file must be preserved as `.v2.bak`, missing at {}",
            backup.display()
        );
        assert_eq!(
            std::fs::read_to_string(&backup).unwrap(),
            v2_contents,
            "backup must be byte-identical to the original v2 file"
        );

        let on_disk: DashboardLayoutSchema = serde_json::from_slice(&std::fs::read(&path).unwrap())
            .expect("v3 replacement must deserialize");
        assert_eq!(on_disk, DashboardLayoutSchema::empty());
        assert_eq!(on_disk.version, 3);
    }

    #[test]
    fn load_unknown_future_version_is_backed_up_and_reset() {
        // Forward-compat path: a future on-disk version that still parses
        // structurally (cells + camelCase schemaVersion) but reports a
        // version we do not know. Hard-reset with a version-suffixed backup.
        let dir = tempdir().unwrap();
        let path = layout_file(dir.path());
        let future = r#"{"schemaVersion":999,"cells":[]}"#;
        std::fs::write(&path, future).unwrap();

        let svc = DashboardLayoutService::new(path.clone());
        let loaded = svc.load().expect("load");

        assert_eq!(loaded, DashboardLayoutSchema::empty());
        assert_eq!(loaded.version, 3);
        let backup = backup_path(&path, 999);
        assert!(backup.exists(), "future-version backup missing");
        assert_eq!(std::fs::read_to_string(&backup).unwrap(), future);
    }

    #[test]
    fn save_is_atomic_no_partial_file_visible() {
        let dir = tempdir().unwrap();
        let path = layout_file(dir.path());
        let svc = DashboardLayoutService::new(path.clone());
        svc.save(&DashboardLayoutSchema {
            version: DASHBOARD_LAYOUT_SCHEMA_VERSION,
            cells: vec![sample_cell()],
        })
        .expect("save");

        // Only the destination file is visible after rename - no `.tmp` leak.
        let entries: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(entries.len(), 1, "unexpected files: {entries:?}");
        assert_eq!(entries[0], DASHBOARD_LAYOUT_FILE_NAME);

        // And the file is fully-parseable, not a partial write.
        let parsed: DashboardLayoutSchema =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).expect("parse");
        assert_eq!(parsed.cells.len(), 1);
        assert_eq!(parsed.cells[0].widget_type, "speed");
    }

    #[test]
    fn current_returns_in_memory_clone_after_load() {
        // Mirrors `SettingsService::current`: `load()` populates `state` and
        // subsequent reads must not re-touch the disk. Guards against future
        // refactors that route `get_dashboard_layout` through `load()` and
        // silently reintroduce a per-invoke read.
        let dir = tempdir().unwrap();
        let path = layout_file(dir.path());
        let svc = DashboardLayoutService::new(path.clone());
        let loaded = svc.load().expect("load");

        let cached = svc.current();
        assert_eq!(cached, loaded);
        assert_eq!(cached, DashboardLayoutSchema::empty());
        assert_eq!(cached.version, 3);
        assert!(cached.cells.is_empty());

        // Mutate the file out-of-band; `current()` must still return the
        // cached value, proving it does not re-parse on every call.
        std::fs::write(&path, b"garbage that would fail to parse").unwrap();
        assert_eq!(svc.current(), DashboardLayoutSchema::empty());
    }

    #[test]
    fn wire_format_pin_test() {
        // Pins the on-wire JSON byte-for-byte. A serde rename, a field
        // reorder, or a `rename_all` flip here would silently break the
        // frontend `DashboardLayoutStore` parsing; this byte-equality
        // assertion catches it before it ships.
        let layout = DashboardLayoutSchema {
            version: 3,
            cells: vec![LayoutCell {
                id: "fixed-cell-id".into(),
                widget_type: "speed".into(),
                col: 1,
                row: 1,
                col_span: 4,
                row_span: 2,
                config: serde_json::Value::Object(Default::default()),
            }],
        };
        let json = serde_json::to_string(&layout).unwrap();
        assert_eq!(
            json,
            r#"{"schemaVersion":3,"cells":[{"id":"fixed-cell-id","type":"speed","col":1,"row":1,"colSpan":4,"rowSpan":2,"config":{}}]}"#
        );
    }
}
