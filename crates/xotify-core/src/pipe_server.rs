use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

use serde::Deserialize;
use tokio::sync::mpsc;

use crate::{
    config::now_ms,
    model::{ActivateTarget, CoreSignal, NotificationEvent, ToastSource, ToastUrgency},
};

pub const PIPE_NAME: &str = r"\\.\pipe\xotify";

#[derive(Debug, Deserialize)]
pub struct PipePushPayload {
    pub title: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub app: Option<String>,
    #[serde(default)]
    pub badge: Option<String>,
    #[serde(default)]
    pub urgency: Option<String>,
    #[serde(default)]
    pub sticky: bool,
    #[serde(default)]
    pub ttl_ms: Option<u64>,
    #[serde(default)]
    pub group_key: Option<String>,
    #[serde(default)]
    pub target_process: Option<String>,
}

pub fn parse_payload(line: &str) -> Option<NotificationEvent> {
    let p: PipePushPayload = serde_json::from_str(line.trim()).ok()?;
    let app_name = p.app.unwrap_or_else(|| "XON".into());
    let urgency = match p.urgency.as_deref().unwrap_or("normal") {
        "error" | "err" | "critical" => ToastUrgency::Error,
        "warn" | "warning" => ToastUrgency::Warning,
        "ok" | "success" => ToastUrgency::Success,
        _ => ToastUrgency::Normal,
    };
    let ttl_ms = if p.sticky { Some(0) } else { p.ttl_ms };
    let activate_target = if let Some(proc_name) = p.target_process {
        ActivateTarget::ProcessName(proc_name)
    } else if app_name.eq_ignore_ascii_case("xon") {
        ActivateTarget::Xon
    } else {
        ActivateTarget::None
    };
    Some(NotificationEvent {
        id: format!("pipe-{}", now_ms()),
        source: ToastSource::XonPipe,
        group_key: p.group_key,
        app_name,
        app_id: None,
        badge_text: p.badge,
        title: p.title,
        body: p.body,
        urgency,
        ttl_ms,
        created_at_ms: now_ms(),
        activate_target,
        media: None,
        win_toast_id: None,
        dismiss_only: false,
    })
}

#[cfg(windows)]
pub fn spawn_pipe_server(
    rt: &tokio::runtime::Handle,
    tx: mpsc::UnboundedSender<CoreSignal>,
    enabled: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
) {
    use tokio::{
        io::{AsyncBufReadExt, BufReader},
        net::windows::named_pipe::ServerOptions,
    };

    rt.spawn(async move {
        let mut first = true;
        while !stop.load(Ordering::Relaxed) {
            let mut opts = ServerOptions::new();
            opts.first_pipe_instance(first);
            first = false;
            let server = match opts.create(PIPE_NAME) {
                Ok(s) => s,
                Err(_) => {
                    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                    continue;
                }
            };
            if server.connect().await.is_err() {
                continue;
            }
            let tx_c = tx.clone();
            let en_c = enabled.clone();
            tokio::spawn(async move {
                let mut reader = BufReader::new(server);
                let mut line = String::new();
                loop {
                    line.clear();
                    match reader.read_line(&mut line).await {
                        Ok(0) | Err(_) => break,
                        Ok(_) => {
                            if en_c.load(Ordering::Relaxed) {
                                if let Some(ev) = parse_payload(&line) {
                                    let _ = tx_c.send(CoreSignal::Toast(ev));
                                }
                            }
                        }
                    }
                }
            });
        }
    });
}

#[cfg(not(windows))]
pub fn spawn_pipe_server(
    _rt: &tokio::runtime::Handle,
    _tx: mpsc::UnboundedSender<CoreSignal>,
    _enabled: Arc<AtomicBool>,
    _stop: Arc<AtomicBool>,
) {
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_xon_push_json() {
        let ev = parse_payload(
            r#"{"title":"mysql 异常退出","body":"code=1","app":"XON","urgency":"error","sticky":true}"#,
        )
        .unwrap();
        assert_eq!(ev.urgency, ToastUrgency::Error);
        assert_eq!(ev.ttl_ms, Some(0));
        assert_eq!(ev.activate_target, ActivateTarget::Xon);
    }
}
