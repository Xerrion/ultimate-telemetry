use std::path::{Path, PathBuf};
use std::sync::RwLock;

use serde::{Deserialize, Serialize};
use thiserror::Error;

pub const SETTINGS_SCHEMA_VERSION: u32 = 3;
pub const SETTINGS_FILE_NAME: &str = "settings.json";
pub const F125_DEFAULT_PORT: u16 = 20777;
pub const FH6_DEFAULT_PORT: u16 = 5300;
const SETTINGS_TMP_SUFFIX: &str = ".tmp";

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum AdapterKind {
    Sim,
    F125,
    Fh6,
    Replay,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct F125Options {}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Fh6Options {}

/// Replay-adapter selection state. `path` is `String` (not `PathBuf`) so
/// the type mirrors the frontend's `path: string` surface and confines
/// the `String -> PathBuf` boundary conversion to the single call site
/// in the pump factory.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ReplayOptions {
    pub path: String,
}

/// Geometry persisted for the floating shift-optimizer overlay window.
/// Values are logical pixels (DIPs) at the OS-reported scale factor so a
/// monitor-DPI change between sessions does not translate into a visually
/// different overlay position.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct OverlayPosition {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

impl Default for OverlayPosition {
    fn default() -> Self {
        Self {
            x: 100,
            y: 80,
            width: 480,
            height: 140,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub schema_version: u32,
    pub adapter: AdapterKind,
    pub udp_port: u16,
    pub log_packets: bool,
    /// When true, the recorder starts capturing automatically whenever the
    /// pump transitions to `Running` on a non-replay adapter. Defaults
    /// `false` so a fresh install never silently fills the user's disk.
    #[serde(default)]
    pub auto_record: bool,
    // Explicit rename: serde's camelCase would otherwise collapse `f1_25`
    // to `f125`, colliding with the `AdapterKind::F125` enum *value*.
    #[serde(rename = "f1_25", default, skip_serializing_if = "Option::is_none")]
    pub f1_25: Option<F125Options>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fh6: Option<Fh6Options>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replay: Option<ReplayOptions>,
    /// Visibility of the shift-optimizer overlay window across launches.
    /// Defaults `false` so a fresh install never pops up a transparent
    /// always-on-top frame the user did not opt into.
    #[serde(default)]
    pub overlay_enabled: bool,
    #[serde(default)]
    pub overlay_position: OverlayPosition,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            schema_version: SETTINGS_SCHEMA_VERSION,
            adapter: AdapterKind::Sim,
            udp_port: F125_DEFAULT_PORT,
            log_packets: false,
            auto_record: false,
            f1_25: None,
            fh6: None,
            replay: None,
            overlay_enabled: false,
            overlay_position: OverlayPosition::default(),
        }
    }
}

#[derive(Debug, Error)]
pub enum SettingsError {
    #[error("io error at {path}: {source}", path = .path.display())]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("parse error: {0}")]
    Parse(#[from] serde_json::Error),
}

pub struct SettingsService {
    path: PathBuf,
    state: RwLock<Settings>,
}

impl SettingsService {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            state: RwLock::new(Settings::default()),
        }
    }

    pub fn current(&self) -> Settings {
        self.state.read().expect("settings lock poisoned").clone()
    }

    pub fn load(&self) -> Result<Settings, SettingsError> {
        let settings = match std::fs::read(&self.path) {
            Ok(bytes) => match serde_json::from_slice::<Settings>(&bytes) {
                Ok(parsed) if parsed.schema_version == SETTINGS_SCHEMA_VERSION => parsed,
                Ok(mut parsed) if can_migrate_additively(parsed.schema_version) => {
                    // v2 -> v3 is purely additive: every new field carries
                    // `#[serde(default)]`, so the v2 file deserialized cleanly
                    // and only the schemaVersion stamp needs updating. We
                    // write the upgraded shape back atomically so a later
                    // launch sees a current-version file.
                    tracing::info!(
                        from = parsed.schema_version,
                        to = SETTINGS_SCHEMA_VERSION,
                        path = %self.path.display(),
                        "settings migrated additively; user fields preserved"
                    );
                    parsed.schema_version = SETTINGS_SCHEMA_VERSION;
                    write_atomic(&self.path, &parsed)?;
                    parsed
                }
                Ok(parsed) => {
                    let backup = backup_path(&self.path, parsed.schema_version);
                    tracing::warn!(
                        found = parsed.schema_version,
                        expected = SETTINGS_SCHEMA_VERSION,
                        path = %self.path.display(),
                        backup = %backup.display(),
                        "settings schema mismatch; preserving file as backup and writing defaults"
                    );
                    // Policy: clobber any pre-existing `.vN.bak` on collision.
                    // A second mismatch on the same version means the user has
                    // not engaged with the prior backup; preserving stale copies
                    // would mask the *current* corruption being captured.
                    std::fs::rename(&self.path, &backup).map_err(|e| SettingsError::Io {
                        path: backup.clone(),
                        source: e,
                    })?;
                    let defaults = Settings::default();
                    write_atomic(&self.path, &defaults)?;
                    defaults
                }
                Err(e) => return Err(e.into()),
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let defaults = Settings::default();
                write_atomic(&self.path, &defaults)?;
                defaults
            }
            Err(e) => {
                return Err(SettingsError::Io {
                    path: self.path.clone(),
                    source: e,
                })
            }
        };

        *self.state.write().expect("settings lock poisoned") = settings.clone();
        Ok(settings)
    }

    pub fn save(&self, next: Settings) -> Result<(), SettingsError> {
        write_atomic(&self.path, &next)?;
        *self.state.write().expect("settings lock poisoned") = next;
        Ok(())
    }
}

fn write_atomic(path: &Path, settings: &Settings) -> Result<(), SettingsError> {
    let bytes = serde_json::to_vec_pretty(settings)?;
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|e| SettingsError::Io {
                path: parent.to_path_buf(),
                source: e,
            })?;
        }
    }
    let tmp = tmp_path(path);
    std::fs::write(&tmp, &bytes).map_err(|e| SettingsError::Io {
        path: tmp.clone(),
        source: e,
    })?;
    std::fs::rename(&tmp, path).map_err(|e| SettingsError::Io {
        path: path.to_path_buf(),
        source: e,
    })?;
    Ok(())
}

fn tmp_path(path: &Path) -> PathBuf {
    let mut buf = path.as_os_str().to_owned();
    buf.push(SETTINGS_TMP_SUFFIX);
    PathBuf::from(buf)
}

fn backup_path(path: &Path, found_version: u32) -> PathBuf {
    let mut buf = path.as_os_str().to_owned();
    buf.push(format!(".v{found_version}.bak"));
    PathBuf::from(buf)
}

/// Schema versions whose on-disk shape is a strict prefix of the current
/// one — every new field added since carries `#[serde(default)]`, so a
/// successful deserialize is proof the file can be re-stamped to the
/// current version without losing or fabricating user data. Versions
/// outside this set fall through to the backup-and-defaults branch.
fn can_migrate_additively(found: u32) -> bool {
    matches!(found, 2)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn settings_file(dir: &Path) -> PathBuf {
        dir.join(SETTINGS_FILE_NAME)
    }

    #[test]
    fn settings_roundtrip() {
        let dir = tempdir().unwrap();
        let path = settings_file(dir.path());
        let svc = SettingsService::new(path.clone());

        let custom = Settings {
            schema_version: SETTINGS_SCHEMA_VERSION,
            adapter: AdapterKind::F125,
            udp_port: 30000,
            log_packets: true,
            auto_record: true,
            f1_25: Some(F125Options::default()),
            fh6: None,
            replay: Some(ReplayOptions {
                path: "C:/sessions/example.ndjson".into(),
            }),
            overlay_enabled: true,
            overlay_position: OverlayPosition {
                x: 200,
                y: 40,
                width: 600,
                height: 160,
            },
        };
        svc.save(custom.clone()).expect("save");

        let raw = std::fs::read_to_string(&path).unwrap();
        assert!(
            raw.contains("\"f1_25\""),
            "saved settings must use the `f1_25` key, got: {raw}"
        );
        assert!(
            raw.contains("\"adapter\": \"f125\""),
            "adapter value must be the camelCase enum form, got: {raw}"
        );
        assert!(
            raw.contains("\"autoRecord\": true"),
            "autoRecord must round-trip in camelCase, got: {raw}"
        );
        assert!(
            raw.contains("\"replay\""),
            "replay options must serialise when set, got: {raw}"
        );
        assert!(
            raw.contains("\"schemaVersion\": 3"),
            "schemaVersion must be 3 after the v2->v3 bump, got: {raw}"
        );
        assert!(
            raw.contains("\"overlayEnabled\": true"),
            "overlayEnabled must round-trip in camelCase, got: {raw}"
        );
        assert!(
            raw.contains("\"overlayPosition\""),
            "overlayPosition must serialise, got: {raw}"
        );

        let svc2 = SettingsService::new(path);
        let loaded = svc2.load().expect("load");
        assert_eq!(loaded, custom);
        assert_eq!(svc2.current(), custom);
    }

    #[test]
    fn settings_load_missing_returns_defaults_and_writes_file() {
        let dir = tempdir().unwrap();
        let path = settings_file(dir.path());
        assert!(!path.exists());

        let svc = SettingsService::new(path.clone());
        let loaded = svc.load().expect("load");

        assert_eq!(loaded, Settings::default());
        assert!(path.exists(), "load should have created the file");

        let raw = std::fs::read_to_string(&path).unwrap();
        let parsed: Settings = serde_json::from_str(&raw).unwrap();
        assert_eq!(parsed, Settings::default());
    }

    #[test]
    fn settings_load_schema_mismatch_overwrites_with_defaults() {
        let dir = tempdir().unwrap();
        let path = settings_file(dir.path());
        std::fs::write(
            &path,
            r#"{"schemaVersion":999,"adapter":"f125","udpPort":12345,"logPackets":true}"#,
        )
        .unwrap();

        let svc = SettingsService::new(path.clone());
        let loaded = svc.load().expect("load");

        assert_eq!(loaded, Settings::default());
        let raw = std::fs::read_to_string(&path).unwrap();
        let parsed: Settings = serde_json::from_str(&raw).unwrap();
        assert_eq!(parsed.schema_version, SETTINGS_SCHEMA_VERSION);
        assert_eq!(parsed.adapter, AdapterKind::Sim);
    }

    #[test]
    fn settings_schema_mismatch_creates_backup() {
        let dir = tempdir().unwrap();
        let path = settings_file(dir.path());
        let original = r#"{"schemaVersion":42,"adapter":"f125","udpPort":12345,"logPackets":true}"#;
        std::fs::write(&path, original).unwrap();

        let svc = SettingsService::new(path.clone());
        svc.load().expect("load");

        let backup = backup_path(&path, 42);
        assert!(backup.exists(), "backup file missing: {}", backup.display());
        let backup_contents = std::fs::read_to_string(&backup).unwrap();
        assert_eq!(
            backup_contents, original,
            "backup must preserve bytes verbatim"
        );
    }

    #[test]
    fn settings_schema_mismatch_clobbers_existing_backup() {
        let dir = tempdir().unwrap();
        let path = settings_file(dir.path());
        let backup = backup_path(&path, 42);
        std::fs::write(&backup, b"STALE_BACKUP_SENTINEL").unwrap();

        let current = r#"{"schemaVersion":42,"adapter":"sim","udpPort":1,"logPackets":false}"#;
        std::fs::write(&path, current).unwrap();

        let svc = SettingsService::new(path.clone());
        svc.load().expect("load");

        let backup_contents = std::fs::read_to_string(&backup).unwrap();
        assert_eq!(
            backup_contents, current,
            "collision must overwrite stale backup with current corrupt file"
        );
    }

    #[test]
    fn settings_load_v1_file_is_backed_up_and_replaced_with_defaults() {
        // v1 predates the additive-migration whitelist (which currently
        // only covers v2 -> v3), so an on-disk v1 file still triggers the
        // hard-reset path: original preserved as `.v1.bak`, fresh defaults
        // written at the current schema version.
        let dir = tempdir().unwrap();
        let path = settings_file(dir.path());
        let v1_contents =
            r#"{"schemaVersion":1,"adapter":"f125","udpPort":20777,"logPackets":true}"#;
        std::fs::write(&path, v1_contents).unwrap();

        let svc = SettingsService::new(path.clone());
        let loaded = svc.load().expect("load");

        assert_eq!(loaded, Settings::default());
        assert_eq!(loaded.schema_version, SETTINGS_SCHEMA_VERSION);
        assert!(!loaded.auto_record);
        assert!(loaded.replay.is_none());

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

        let on_disk: Settings = serde_json::from_slice(&std::fs::read(&path).unwrap())
            .expect("replacement must deserialize");
        assert_eq!(on_disk, Settings::default());
        assert_eq!(on_disk.schema_version, SETTINGS_SCHEMA_VERSION);
    }

    #[test]
    fn settings_load_v2_file_migrates_additively_preserving_user_fields() {
        // The v2 -> v3 bump adds only fields carrying `#[serde(default)]`
        // (overlayEnabled, overlayPosition). A real v2 file from a user
        // who previously customised adapter/port/etc. must keep every one
        // of those values; only the schemaVersion stamp updates and the
        // new fields take their documented defaults. No `.v2.bak` is
        // written — additive migration is non-destructive.
        let dir = tempdir().unwrap();
        let path = settings_file(dir.path());
        let v2_contents = r#"{
            "schemaVersion": 2,
            "adapter": "f125",
            "udpPort": 20777,
            "logPackets": true,
            "autoRecord": true,
            "f1_25": {},
            "replay": { "path": "C:/sessions/saved.ndjson" }
        }"#;
        std::fs::write(&path, v2_contents).unwrap();

        let svc = SettingsService::new(path.clone());
        let loaded = svc.load().expect("load");

        assert_eq!(loaded.schema_version, SETTINGS_SCHEMA_VERSION);
        assert_eq!(loaded.schema_version, 3);
        assert_eq!(loaded.adapter, AdapterKind::F125);
        assert_eq!(loaded.udp_port, 20777);
        assert!(loaded.log_packets);
        assert!(loaded.auto_record);
        assert_eq!(loaded.f1_25, Some(F125Options::default()));
        assert_eq!(
            loaded.replay,
            Some(ReplayOptions {
                path: "C:/sessions/saved.ndjson".into()
            })
        );
        assert!(
            !loaded.overlay_enabled,
            "new overlayEnabled field must default to false on migration"
        );
        assert_eq!(loaded.overlay_position, OverlayPosition::default());

        let backup_v2 = backup_path(&path, 2);
        assert!(
            !backup_v2.exists(),
            "additive migration must not write a `.v2.bak`, found {}",
            backup_v2.display()
        );

        let on_disk: Settings = serde_json::from_slice(&std::fs::read(&path).unwrap())
            .expect("migrated file must deserialize");
        assert_eq!(on_disk, loaded);
        assert_eq!(on_disk.schema_version, 3);
    }

    #[test]
    fn settings_save_is_atomic_no_tmp_leak() {
        let dir = tempdir().unwrap();
        let path = settings_file(dir.path());
        let svc = SettingsService::new(path.clone());
        svc.save(Settings::default()).expect("save");

        let entries: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(entries.len(), 1, "unexpected files: {:?}", entries);
        assert_eq!(entries[0], SETTINGS_FILE_NAME);
    }
}
