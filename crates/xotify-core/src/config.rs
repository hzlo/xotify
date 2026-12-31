use std::{
    fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use crate::model::{AppConfig, HistoryItem};

const CONFIG_FILE: &str = "config.json";
const HISTORY_FILE: &str = "history.json";
pub const MAX_HISTORY: usize = 150;

pub fn data_dir() -> PathBuf {
    if let Ok(custom) = std::env::var("XOTIFY_DATA_DIR") {
        let trimmed = custom.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            return dir.to_path_buf();
        }
    }
    PathBuf::from(".")
}

pub fn config_path() -> PathBuf {
    data_dir().join(CONFIG_FILE)
}

pub fn history_path() -> PathBuf {
    data_dir().join(HISTORY_FILE)
}

pub fn load_config() -> AppConfig {
    let path = config_path();
    let mut cfg = fs::read_to_string(&path)
        .ok()
        .and_then(|s| serde_json::from_str::<AppConfig>(&s).ok())
        .unwrap_or_default();
    cfg.clamp();
    cfg
}

pub fn save_config(cfg: &AppConfig) -> Result<(), String> {
    let mut clamped = cfg.clone();
    clamped.clamp();
    atomic_write_json(&config_path(), &clamped)
}

pub fn load_history() -> Vec<HistoryItem> {
    let path = history_path();
    let mut items = fs::read_to_string(&path)
        .ok()
        .and_then(|s| serde_json::from_str::<Vec<HistoryItem>>(&s).ok())
        .unwrap_or_default();
    items.truncate(MAX_HISTORY);
    items
}

pub fn save_history(items: &[HistoryItem]) -> Result<(), String> {
    let slice = if items.len() > MAX_HISTORY {
        &items[..MAX_HISTORY]
    } else {
        items
    };
    atomic_write_json(&history_path(), slice)
}

fn atomic_write_json<T: serde::Serialize + ?Sized>(path: &Path, val: &T) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let tmp = path.with_extension("json.tmp");
    let bytes = serde_json::to_vec_pretty(val).map_err(|e| e.to_string())?;
    fs::write(&tmp, bytes).map_err(|e| e.to_string())?;
    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        e.to_string()
    })
}

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

pub fn format_hhmm(ts_ms: i64) -> String {
    // Convert UTC epoch ms to local time using Windows GetLocalTime offset approximation
    let secs = ts_ms / 1000;
    let offset_secs = local_utc_offset_secs();
    let local = (secs + offset_secs).rem_euclid(86400);
    let h = local / 3600;
    let m = (local % 3600) / 60;
    format!("{h:02}:{m:02}")
}

#[cfg(windows)]
fn local_utc_offset_secs() -> i64 {
    use windows::Win32::System::Time::{GetTimeZoneInformation, TIME_ZONE_INFORMATION};
    let mut tzi = TIME_ZONE_INFORMATION::default();
    let mode = unsafe { GetTimeZoneInformation(&mut tzi) };
    // TIME_ZONE_ID_DAYLIGHT == 2
    let bias_mins = if mode == 2 {
        tzi.Bias + tzi.DaylightBias
    } else {
        tzi.Bias + tzi.StandardBias
    };
    -(bias_mins as i64) * 60
}

#[cfg(not(windows))]
fn local_utc_offset_secs() -> i64 {
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_hhmm_valid_format() {
        let s = format_hhmm(now_ms());
        assert_eq!(s.len(), 5);
        assert_eq!(&s[2..3], ":");
    }
}
