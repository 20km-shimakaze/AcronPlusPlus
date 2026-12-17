// 保留旧配置字段以兼容已有文件。应用不会根据这些字段启动更新。
use codex_plus_core::settings::{BackendSettings, SettingsStore};
use serde_json::json;

#[test]
fn update_checks_and_downloads_default_to_off() {
    let defaults = BackendSettings::default();
    assert!(!defaults.update_auto_check);
    assert!(!defaults.update_auto_download);
    assert!(defaults.update_skipped_version.is_empty());

    let raw = serde_json::to_value(&defaults).unwrap();
    assert_eq!(raw["updateAutoCheck"], json!(false));
    assert_eq!(raw["updateSkippedVersion"], json!(""));

    // 旧 settings.json 没有这两个键：默认关闭检查和下载。
    let settings: BackendSettings = serde_json::from_value(json!({
        "enhancementsEnabled": true,
    }))
    .unwrap();
    assert!(!settings.update_auto_check);
    assert!(!settings.update_auto_download);
    assert!(settings.update_skipped_version.is_empty());
}

#[test]
fn update_reminder_round_trips_and_partial_updates() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("settings.json");
    let store = SettingsStore::new(path.clone());

    let mut settings = BackendSettings::default();
    settings.update_auto_check = false;
    store.save(&settings).unwrap();
    assert!(!store.load().unwrap().update_auto_check);

    // 部分更新必须命中 merge_known_setting_fields 白名单，且不动别的键。
    store
        .update(json!({"updateSkippedVersion": " v1.12.0 "}))
        .unwrap();
    let loaded = store.load().unwrap();
    assert_eq!(loaded.update_skipped_version, "v1.12.0");
    assert!(!loaded.update_auto_check);

    store.update(json!({"updateAutoCheck": true})).unwrap();
    let raw: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(raw["updateAutoCheck"], json!(true));
    assert_eq!(raw["updateSkippedVersion"], json!("v1.12.0"));
}

// 旧文件没有该键时保持关闭，仍可部分更新旧配置。
#[test]
fn update_auto_download_defaults_off_and_partial_updates() {
    assert!(!BackendSettings::default().update_auto_download);
    let settings: BackendSettings = serde_json::from_value(json!({ "updateAutoCheck": true })).unwrap();
    assert!(!settings.update_auto_download);

    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("settings.json");
    let store = SettingsStore::new(path.clone());
    store.save(&BackendSettings::default()).unwrap();
    store.update(json!({"updateAutoDownload": false})).unwrap();
    assert!(!store.load().unwrap().update_auto_download);
    let raw: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(raw["updateAutoDownload"], json!(false));
}

#[tokio::test]
async fn application_update_checker_is_disabled() {
    let error = codex_plus_core::update::check_for_update("0.0.0").await.unwrap_err();
    assert!(error.to_string().contains("已禁用"));
}
