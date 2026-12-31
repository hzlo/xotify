use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, UNIX_EPOCH},
};

use rusqlite::{params, Connection};
use serde_json::Value;
use tokio::sync::mpsc;

use crate::{
    config::now_ms,
    model::{
        ActivateTarget, AgentLivePhase, AgentLiveSnapshot, CoreSignal, NotificationEvent,
        ToastSource, ToastUrgency,
    },
};

const DB_NAME: &str = "conversation_summaries.db";

#[derive(Debug, Clone)]
struct ConvRow {
    id: String,
    title: String,
    status: String,
    not_fully_idle: bool,
    parent_id: String,
    nesting_depth: i64,
    workspace: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Running,
    Background,
    Waiting,
    Completed,
    Failed,
}

impl Phase {
    fn is_active(self) -> bool {
        matches!(self, Self::Running | Self::Background | Self::Waiting)
    }
}

fn classify_phase(status: &str, not_fully_idle: bool, has_active_child: bool) -> Phase {
    let s = status.to_ascii_uppercase();
    if s.contains("WAITING") || s.contains("PERMISSION") || s.contains("USER_INPUT") {
        Phase::Waiting
    } else if s.contains("FAIL") || s.contains("ERROR") {
        Phase::Failed
    } else if s.contains("RUNNING") || s.contains("IN_PROGRESS") || s.contains("BUSY") {
        Phase::Running
    } else if not_fully_idle || has_active_child {
        Phase::Background
    } else {
        Phase::Completed
    }
}

fn candidate_dirs() -> Vec<PathBuf> {
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from);
    let Some(home) = home else {
        return Vec::new();
    };
    [
        ".gemini/antigravity",
        ".gemini/antigravity-ide",
        ".gemini/antigravity-cli",
    ]
    .into_iter()
    .map(|rel| home.join(rel))
    .filter(|p| p.join(DB_NAME).exists())
    .collect()
}

fn db_stamp(dir: &Path) -> Option<(u128, u64, u128, u64)> {
    let meta_pair = |name: &str| -> (u128, u64) {
        fs::metadata(dir.join(name))
            .ok()
            .map(|m| {
                let ts = m
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map(|d| d.as_millis())
                    .unwrap_or(0);
                (ts, m.len())
            })
            .unwrap_or((0, 0))
    };
    let (m1, s1) = meta_pair(DB_NAME);
    if m1 == 0 && s1 == 0 {
        return None;
    }
    let (m2, s2) = meta_pair("conversation_summaries.db-wal");
    Some((m1, s1, m2, s2))
}

fn workspace_name(uris: Option<&str>) -> Option<String> {
    let raw = uris?;
    let arr = serde_json::from_str::<Value>(raw).ok()?;
    let first = arr.as_array()?.iter().find_map(|v| v.as_str())?;
    let cleaned = first.trim().trim_end_matches('/');
    let seg = cleaned.rsplit('/').next()?;
    let decoded = percent_decode(seg);
    if decoded.is_empty() {
        None
    } else {
        Some(decoded)
    }
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hi = (bytes[i + 1] as char).to_digit(16);
            let lo = (bytes[i + 2] as char).to_digit(16);
            if let (Some(h), Some(l)) = (hi, lo) {
                out.push((h * 16 + l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn read_snapshot(dir: &Path, scratch_dir: &Path) -> Option<Vec<ConvRow>> {
    let _ = fs::create_dir_all(scratch_dir);
    let dst_db = scratch_dir.join(DB_NAME);
    for suf in ["", "-wal", "-shm"] {
        let src = dir.join(format!("{DB_NAME}{suf}"));
        let dst = scratch_dir.join(format!("{DB_NAME}{suf}"));
        if src.exists() {
            let _ = fs::copy(&src, &dst);
        } else {
            let _ = fs::remove_file(&dst);
        }
    }
    let conn = Connection::open(&dst_db).ok()?;
    let mut stmt = conn
        .prepare(
            "SELECT conversation_id, title, workspace_uris, status, \
                    COALESCE(not_fully_idle, 0), COALESCE(parent_conversation_id, ''), \
                    COALESCE(nesting_depth, 0) \
             FROM conversation_summaries \
             ORDER BY last_modified_time DESC LIMIT 64",
        )
        .or_else(|_| {
            conn.prepare(
                "SELECT conversation_id, title, workspace_uris, status, \
                        0, COALESCE(parent_conversation_id, ''), COALESCE(nesting_depth, 0) \
                 FROM conversation_summaries \
                 ORDER BY last_modified_time DESC LIMIT 64",
            )
        })
        .ok()?;
    let rows = stmt
        .query_map(params![], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, Option<String>>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, Option<String>>(3)?,
                row.get::<_, i64>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, i64>(6)?,
            ))
        })
        .ok()?;
    let mut out = Vec::new();
    for row in rows.flatten() {
        let id = row.0.trim().to_string();
        if id.is_empty() {
            continue;
        }
        let title = row
            .1
            .unwrap_or_default()
            .trim()
            .chars()
            .take(64)
            .collect::<String>();
        let workspace = workspace_name(row.2.as_deref());
        let status = row.3.unwrap_or_default();
        out.push(ConvRow {
            id,
            title: if title.is_empty() {
                "Antigravity 会话".into()
            } else {
                title
            },
            status,
            not_fully_idle: row.4 != 0,
            parent_id: row.5.trim().to_string(),
            nesting_depth: row.6,
            workspace,
        });
    }
    Some(out)
}

pub fn spawn_agy_watcher(
    tx: mpsc::UnboundedSender<CoreSignal>,
    enabled: Arc<AtomicBool>,
    pin_agent: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
) {
    std::thread::Builder::new()
        .name("xotify-agy".into())
        .spawn(move || {
            let scratch = std::env::temp_dir().join(format!("xotify-agy-{}", std::process::id()));
            let mut stamps: HashMap<PathBuf, (u128, u64, u128, u64)> = HashMap::new();
            let mut known: HashMap<String, Phase> = HashMap::new();
            let mut active_since: HashMap<String, i64> = HashMap::new();
            let mut initialized = false;
            let mut last_pin_agent = pin_agent.load(Ordering::Relaxed);
            let mut live_card_shown = false;
            let mut last_live_sig: Option<(String, Phase, usize)> = None;

            while !stop.load(Ordering::Relaxed) {
                let pin_now = pin_agent.load(Ordering::Relaxed);
                let pin_toggled = pin_now != last_pin_agent;
                last_pin_agent = pin_now;

                if (!pin_now || !enabled.load(Ordering::Relaxed)) && live_card_shown {
                    let _ = tx.send(CoreSignal::AgentLive(None));
                    live_card_shown = false;
                    last_live_sig = None;
                }

                if enabled.load(Ordering::Relaxed) {
                    let mut all_rows: Vec<(ConvRow, Phase)> = Vec::new();
                    let mut any_changed = !initialized || pin_toggled;

                    for (idx, dir) in candidate_dirs().into_iter().enumerate() {
                        let Some(st) = db_stamp(&dir) else { continue };
                        let changed = stamps.get(&dir).copied() != Some(st);
                        if changed {
                            any_changed = true;
                            stamps.insert(dir.clone(), st);
                        }
                        if !any_changed {
                            continue;
                        }
                        let sub = scratch.join(format!("s{idx}"));
                        let Some(rows) = read_snapshot(&dir, &sub) else { continue };
                        let mut active_parents = std::collections::HashSet::new();
                        for r in &rows {
                            if !r.parent_id.is_empty() || r.nesting_depth > 0 {
                                let p = classify_phase(&r.status, r.not_fully_idle, false);
                                if p.is_active() && !r.parent_id.is_empty() {
                                    active_parents.insert(r.parent_id.clone());
                                }
                            }
                        }
                        for row in rows {
                            if row.nesting_depth > 0 || !row.parent_id.is_empty() {
                                continue;
                            }
                            let has_child = active_parents.contains(&row.id);
                            let next = classify_phase(&row.status, row.not_fully_idle, has_child);
                            if next.is_active() {
                                active_since.entry(row.id.clone()).or_insert_with(now_ms);
                            } else {
                                active_since.remove(&row.id);
                            }
                            all_rows.push((row, next));
                        }
                    }

                    if any_changed {
                        // 1. Detect state transitions to emit fresh one-shot completion / error / waiting toasts
                        for (row, next) in &all_rows {
                            let prev = known.insert(row.id.clone(), *next);
                            if !initialized || prev == Some(*next) {
                                continue;
                            }
                            let body = match &row.workspace {
                                Some(ws) => format!("工作区: {ws} · 点击切回 Antigravity"),
                                None => "点击卡片切回 Antigravity 查看详情".into(),
                            };
                            match (prev, *next) {
                                (Some(p), Phase::Completed) if p.is_active() => {
                                    let _ = tx.send(CoreSignal::Toast(NotificationEvent {
                                        id: format!("agy-done-{}-{}", row.id, now_ms()),
                                        source: ToastSource::Antigravity,
                                        group_key: None,
                                        app_name: "Antigravity".into(),
                                        app_id: Some("electron.app.Antigravity".into()),
                                        badge_text: Some("已完成".into()),
                                        title: format!("任务已完成 · {}", row.title),
                                        body,
                                        urgency: ToastUrgency::Success,
                                        ttl_ms: None,
                                        created_at_ms: now_ms(),
                                        activate_target: ActivateTarget::Antigravity,
                                        media: None,
                                        win_toast_id: None,
                                        dismiss_only: false,
                                    }));
                                }
                                (_, Phase::Failed) => {
                                    let _ = tx.send(CoreSignal::Toast(NotificationEvent {
                                        id: format!("agy-fail-{}-{}", row.id, now_ms()),
                                        source: ToastSource::Antigravity,
                                        group_key: None,
                                        app_name: "Antigravity".into(),
                                        app_id: Some("electron.app.Antigravity".into()),
                                        badge_text: Some("执行异常".into()),
                                        title: format!("任务执行异常 · {}", row.title),
                                        body,
                                        urgency: ToastUrgency::Error,
                                        ttl_ms: Some(0),
                                        created_at_ms: now_ms(),
                                        activate_target: ActivateTarget::Antigravity,
                                        media: None,
                                        win_toast_id: None,
                                        dismiss_only: false,
                                    }));
                                }
                                (_, Phase::Waiting) if !pin_now => {
                                    let _ = tx.send(CoreSignal::Toast(NotificationEvent {
                                        id: format!("agy-wait-{}-{}", row.id, now_ms()),
                                        source: ToastSource::Antigravity,
                                        group_key: Some(format!("agy-wait:{}", row.id)),
                                        app_name: "Antigravity".into(),
                                        app_id: Some("electron.app.Antigravity".into()),
                                        badge_text: Some("等待确认".into()),
                                        title: format!("等待审批或回复 · {}", row.title),
                                        body,
                                        urgency: ToastUrgency::Warning,
                                        ttl_ms: Some(0),
                                        created_at_ms: now_ms(),
                                        activate_target: ActivateTarget::Antigravity,
                                        media: None,
                                        win_toast_id: None,
                                        dismiss_only: false,
                                    }));
                                }
                                _ => {}
                            }
                        }

                        // 2. Maintain the superordinate bottom Live Agent widget ONLY while active
                        if pin_now {
                            let active_rows: Vec<&(ConvRow, Phase)> = all_rows
                                .iter()
                                .filter(|(_, p)| p.is_active())
                                .collect();
                            if let Some((focus_row, focus_phase)) = active_rows
                                .iter()
                                .find(|(_, p)| *p == Phase::Waiting)
                                .or_else(|| active_rows.iter().find(|(_, p)| *p == Phase::Running))
                                .or_else(|| active_rows.first())
                                .copied()
                            {
                                let sig = (focus_row.id.clone(), *focus_phase, active_rows.len());
                                if !live_card_shown || last_live_sig.as_ref() != Some(&sig) {
                                    let live_phase = match focus_phase {
                                        Phase::Waiting => AgentLivePhase::Waiting,
                                        Phase::Background => AgentLivePhase::Background,
                                        _ => AgentLivePhase::Running,
                                    };
                                    let started = *active_since
                                        .get(&focus_row.id)
                                        .unwrap_or(&now_ms());
                                    let _ = tx.send(CoreSignal::AgentLive(Some(
                                        AgentLiveSnapshot {
                                            conversation_id: focus_row.id.clone(),
                                            title: focus_row.title.clone(),
                                            workspace: focus_row.workspace.clone(),
                                            phase: live_phase,
                                            active_count: active_rows.len(),
                                            started_at_ms: started,
                                        },
                                    )));
                                    live_card_shown = true;
                                    last_live_sig = Some(sig);
                                }
                            } else if live_card_shown {
                                let _ = tx.send(CoreSignal::AgentLive(None));
                                live_card_shown = false;
                                last_live_sig = None;
                            }
                        }
                        initialized = true;
                    }
                }
                std::thread::sleep(Duration::from_millis(900));
            }
            let _ = fs::remove_dir_all(&scratch);
        })
        .ok();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phase_classification_and_workspace_decode() {
        assert_eq!(classify_phase("WAITING_FOR_USER_INPUT", false, false), Phase::Waiting);
        assert_eq!(classify_phase("CASCADE_RUN_STATUS_RUNNING", true, false), Phase::Running);
        assert_eq!(classify_phase("CASCADE_RUN_STATUS_IDLE", true, false), Phase::Background);
        assert_eq!(classify_phase("CASCADE_RUN_STATUS_IDLE", false, true), Phase::Background);
        assert_eq!(classify_phase("CASCADE_RUN_STATUS_IDLE", false, false), Phase::Completed);
        assert_eq!(
            workspace_name(Some(r#"["file:///d%3A/projects/private/xon-v2"]"#)),
            Some("xon-v2".into())
        );
    }
}
