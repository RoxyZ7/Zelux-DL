//! IPC operations for local AI agents (MCP) and the CLI (`zeluxdl-native-host`).
//!
//! Disabled by default (`settings.mcp.enabled == false`); removing items here
//! never deletes files on disk.

use super::{Core, capture::NewItem, capture::StartMode};
use crate::events::CoreEvent;
use crate::model::{DownloadItem, Progress, Status};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::time::Duration;

const MAX_WAIT_SECS: u64 = 30 * 60;
const DEFAULT_WAIT_SECS: u64 = 5 * 60;
const MAX_LIST_LIMIT: usize = 500;

fn fail(code: &str, message: impl Into<String>) -> Value {
    json!({"ok": false, "error": {"code": code, "message": message.into()}})
}

fn opt_str<'a>(msg: &'a Value, key: &str) -> Option<&'a str> {
    msg.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn str_list(msg: &Value, key: &str) -> Option<Vec<String>> {
    msg.get(key).and_then(Value::as_array).map(|arr| {
        arr.iter()
            .filter_map(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
            .collect()
    })
}

fn valid_download_url(raw: &str) -> bool {
    if raw.starts_with("magnet:") {
        return raw.len() > "magnet:".len();
    }
    url::Url::parse(raw)
        .is_ok_and(|u| matches!(u.scheme(), "http" | "https" | "ftp" | "ftps") && u.has_host())
}

fn item_summary(item: &DownloadItem, progress: Option<&Progress>) -> Value {
    json!({
        "id": item.id,
        "kind": item.kind,
        "url": item.url,
        "fileName": item.file_name,
        "saveDir": item.save_dir,
        "path": item.path(),
        "size": item.size,
        "downloaded": progress.map_or(item.downloaded, |p| p.downloaded),
        "status": progress.map_or(item.status, |p| p.status),
        "speed": progress.map_or(0, |p| p.speed),
        "etaSecs": progress.and_then(|p| p.eta_secs),
        "category": item.category,
        "queueId": item.queue_id,
        "description": item.description,
        "addedAt": item.added_at,
        "finishedAt": item.finished_at,
        "error": item.error,
        "trashed": item.trashed,
        "fileMissing": item.file_missing,
    })
}

impl Core {
    pub(crate) async fn handle_mcp_message(&self, op: &str, msg: &Value) -> Value {
        if !self.settings().mcp.enabled {
            return fail(
                "mcp_disabled",
                "AI agents and CLI access is turned off in ZeluxDL Settings (Settings -> Advanced).",
            );
        }
        match op {
            "add_download" => self.mcp_add_download(msg),
            "list_downloads" => self.mcp_list_downloads(msg),
            "get_download" => self.mcp_get_download(msg),
            "wait_for_download" => self.mcp_wait_for_download(msg).await,
            "pause_downloads" => self.mcp_pause_downloads(msg),
            "resume_downloads" => self.mcp_resume_downloads(msg),
            "remove_downloads" => self.mcp_remove_downloads(msg).await,
            "get_statistics" => match self.statistics() {
                Ok(statistics) => json!({"ok": true, "statistics": statistics}),
                Err(e) => fail("app_error", e.to_string()),
            },
            "list_queues" => {
                let queues = self.0.state.lock().queues.clone();
                json!({"ok": true, "queues": queues})
            }
            "start_queue" => self.mcp_queue_action(msg, true),
            "stop_queue" => self.mcp_queue_action(msg, false),
            "set_speed_limit" => self.mcp_set_speed_limit(msg),
            "show_prism" => {
                self.emit(CoreEvent::ShowMain);
                json!({"ok": true})
            }
            _ => fail("bad_request", format!("unknown MCP operation '{op}'")),
        }
    }

    fn mcp_add_download(&self, msg: &Value) -> Value {
        let Some(url) = opt_str(msg, "url") else {
            return fail("bad_request", "missing url");
        };
        if !valid_download_url(url) {
            return fail(
                "bad_request",
                "url must be http://, https://, ftp://, ftps://, or magnet:",
            );
        }
        let file_name = opt_str(msg, "fileName").and_then(|raw| {
            let base = raw.rsplit(['/', '\\']).next().unwrap_or(raw).trim();
            (!base.is_empty() && base != "." && base != "..").then(|| super::sanitize_name(base))
        });
        let queue_id = opt_str(msg, "queueId").map(String::from);
        if let Some(qid) = &queue_id
            && !self.0.state.lock().queues.iter().any(|q| &q.id == qid)
        {
            return fail("not_found", format!("unknown queue '{qid}'"));
        }
        let mode = if let Some(qid) = queue_id {
            StartMode::Queue(qid)
        } else if msg.get("start").and_then(Value::as_bool) == Some(false) {
            StartMode::Later
        } else {
            StartMode::Now
        };
        let entry = NewItem {
            url: url.to_string(),
            file_name,
            save_dir: opt_str(msg, "saveDir").map(PathBuf::from),
            category: opt_str(msg, "category").map(String::from),
            description: opt_str(msg, "description").unwrap_or("").to_string(),
            referer: opt_str(msg, "referer").map(String::from),
            ..Default::default()
        };
        match self.add_items(vec![entry], mode) {
            Ok(items) => {
                let first = items.first().map(|i| item_summary(i, None));
                json!({"ok": true, "item": first})
            }
            Err(e) => fail("app_error", e.to_string()),
        }
    }

    fn mcp_list_downloads(&self, msg: &Value) -> Value {
        let status_filter = opt_str(msg, "status");
        let category_filter = opt_str(msg, "category");
        let queue_filter = opt_str(msg, "queueId");
        let search = opt_str(msg, "search").map(str::to_ascii_lowercase);
        let limit = msg
            .get("limit")
            .and_then(Value::as_u64)
            .map(|n| (n as usize).clamp(1, MAX_LIST_LIMIT))
            .unwrap_or(100);

        let st = self.0.state.lock();
        let mut items: Vec<(&DownloadItem, Option<Progress>)> = st
            .items
            .values()
            .filter(|item| {
                if status_filter == Some("trashed") {
                    if !item.trashed {
                        return false;
                    }
                } else if item.trashed {
                    return false;
                }
                if let Some(f) = status_filter
                    && f != "all"
                    && f != "trashed"
                {
                    let matches = match f {
                        "active" => item.status.is_active(),
                        "queued" => item.status == Status::Queued,
                        "completed" => item.status == Status::Completed,
                        "failed" => item.status == Status::Failed,
                        "paused" => item.status == Status::Paused,
                        "idle" => item.status == Status::Idle,
                        other => item.status.as_str() == other,
                    };
                    if !matches {
                        return false;
                    }
                }
                if let Some(cat) = category_filter
                    && item.category != cat
                {
                    return false;
                }
                if let Some(q) = queue_filter
                    && item.queue_id.as_deref() != Some(q)
                {
                    return false;
                }
                if let Some(q) = &search {
                    let hit = item.file_name.to_ascii_lowercase().contains(q)
                        || item.url.to_ascii_lowercase().contains(q)
                        || item.description.to_ascii_lowercase().contains(q);
                    if !hit {
                        return false;
                    }
                }
                true
            })
            .map(|item| {
                let prog = st.jobs.get(&item.id).map(|j| j.progress(item));
                (item, prog)
            })
            .collect();

        items.sort_by_key(|a| std::cmp::Reverse(a.0.added_at));
        let total = items.len();
        let out: Vec<Value> = items
            .into_iter()
            .take(limit)
            .map(|(item, prog)| item_summary(item, prog.as_ref()))
            .collect();
        json!({"ok": true, "items": out, "total": total})
    }

    fn mcp_get_download(&self, msg: &Value) -> Value {
        let Some(id) = opt_str(msg, "id") else {
            return fail("bad_request", "missing id");
        };
        let st = self.0.state.lock();
        let Some(item) = st.items.get(id) else {
            return fail("not_found", format!("unknown download '{id}'"));
        };
        let prog = st.jobs.get(id).map(|j| j.progress(item));
        json!({"ok": true, "item": item_summary(item, prog.as_ref())})
    }

    async fn mcp_wait_for_download(&self, msg: &Value) -> Value {
        let Some(id) = opt_str(msg, "id").map(String::from) else {
            return fail("bad_request", "missing id");
        };
        let secs = msg
            .get("timeoutSecs")
            .and_then(Value::as_u64)
            .unwrap_or(DEFAULT_WAIT_SECS)
            .clamp(1, MAX_WAIT_SECS);
        let deadline = tokio::time::Instant::now() + Duration::from_secs(secs);
        // Subscribe before checking current state so no completion event is missed.
        let mut rx = self.subscribe();

        loop {
            let Some(item) = self.item(&id) else {
                return fail("not_found", format!("unknown download '{id}'"));
            };
            if item.trashed || matches!(item.status, Status::Completed | Status::Failed) {
                return json!({
                    "ok": true,
                    "done": true,
                    "timedOut": false,
                    "item": item_summary(&item, None),
                });
            }
            match tokio::time::timeout_at(deadline, rx.recv()).await {
                Ok(Ok(
                    CoreEvent::Completed(it) | CoreEvent::Failed(it) | CoreEvent::ItemUpdated(it),
                )) if it.id == id => {
                    if it.trashed || matches!(it.status, Status::Completed | Status::Failed) {
                        return json!({
                            "ok": true,
                            "done": true,
                            "timedOut": false,
                            "item": item_summary(&it, None),
                        });
                    }
                }
                Ok(Ok(CoreEvent::ItemsRemoved(ids))) if ids.iter().any(|x| x == &id) => {
                    return fail("not_found", format!("download '{id}' was removed"));
                }
                Ok(Ok(_)) | Ok(Err(tokio::sync::broadcast::error::RecvError::Lagged(_))) => {
                    continue;
                }
                Ok(Err(_)) | Err(_) => {
                    let latest = self.item(&id).map(|it| item_summary(&it, None));
                    return json!({
                        "ok": true,
                        "done": false,
                        "timedOut": true,
                        "item": latest,
                    });
                }
            }
        }
    }

    fn mcp_pause_downloads(&self, msg: &Value) -> Value {
        let all = msg.get("all").and_then(Value::as_bool) == Some(true);
        let ids = str_list(msg, "ids");
        let count = if all || ids.is_none() {
            let active: Vec<String> = self
                .0
                .state
                .lock()
                .items
                .values()
                .filter(|i| !i.trashed && (i.status.is_active() || i.status == Status::Queued))
                .map(|i| i.id.clone())
                .collect();
            let n = active.len();
            self.pause_all();
            n
        } else {
            let list = ids.unwrap_or_default();
            let n = list.len();
            self.pause_items(&list);
            n
        };
        json!({"ok": true, "paused": count})
    }

    fn mcp_resume_downloads(&self, msg: &Value) -> Value {
        let all = msg.get("all").and_then(Value::as_bool) == Some(true);
        let ids = str_list(msg, "ids");
        let count = if all || ids.is_none() {
            let resumable: Vec<String> = self
                .0
                .state
                .lock()
                .items
                .values()
                .filter(|i| {
                    !i.trashed && matches!(i.status, Status::Idle | Status::Paused | Status::Failed)
                })
                .map(|i| i.id.clone())
                .collect();
            let n = resumable.len();
            self.resume_all();
            n
        } else {
            let list = ids.unwrap_or_default();
            let n = list.len();
            self.start_items(&list);
            n
        };
        json!({"ok": true, "resumed": count})
    }

    async fn mcp_remove_downloads(&self, msg: &Value) -> Value {
        if msg.get("deleteFiles").and_then(Value::as_bool) == Some(true) {
            return fail(
                "bad_request",
                "Removing downloads via MCP or CLI never deletes files on disk.",
            );
        }
        let Some(ids) = str_list(msg, "ids").filter(|v| !v.is_empty()) else {
            return fail("bad_request", "missing ids");
        };
        let permanent = msg.get("permanent").and_then(Value::as_bool) == Some(true);
        let existing = ids.iter().filter(|id| self.item(id).is_some()).count();
        // Security invariant: never delete downloaded files on disk via MCP/CLI.
        match self.delete_items(&ids, false, permanent).await {
            Ok(()) => json!({"ok": true, "removed": existing, "filesDeleted": false}),
            Err(e) => fail("app_error", e.to_string()),
        }
    }

    fn mcp_queue_action(&self, msg: &Value, start: bool) -> Value {
        let id = opt_str(msg, "id").unwrap_or("main");
        if !self.0.state.lock().queues.iter().any(|q| q.id == id) {
            return fail("not_found", format!("unknown queue '{id}'"));
        }
        if start {
            self.start_queue(id);
        } else {
            self.stop_queue(id);
        }
        json!({"ok": true, "queueId": id, "running": start})
    }

    fn mcp_set_speed_limit(&self, msg: &Value) -> Value {
        let enabled = msg.get("enabled").and_then(Value::as_bool);
        let bytes = msg
            .get("bytesPerSec")
            .or_else(|| msg.get("limit"))
            .and_then(Value::as_u64);
        if enabled.is_some() || bytes.is_some() {
            let mut downloads = serde_json::Map::new();
            if let Some(on) = enabled {
                downloads.insert("speedLimiterEnabled".into(), Value::Bool(on));
            }
            if let Some(b) = bytes {
                downloads.insert("speedLimit".into(), Value::from(b));
            }
            if let Err(e) = self.update_settings(&json!({"downloads": downloads})) {
                return fail("app_error", e.to_string());
            }
        }
        let s = self.settings();
        json!({
            "ok": true,
            "enabled": s.downloads.speed_limiter_enabled,
            "bytesPerSec": s.downloads.speed_limit,
        })
    }
}

#[cfg(test)]
mod tests {
    use crate::ipc::IpcHandler;
    use crate::manager::{Core, CoreOptions};
    use crate::model::{DownloadItem, Status};
    use serde_json::json;

    async fn test_core(dir: &std::path::Path) -> Core {
        Core::start(CoreOptions {
            data_dir: dir.to_path_buf(),
            ipc: false,
            clipboard: false,
        })
        .await
        .unwrap()
    }

    #[tokio::test]
    async fn mcp_is_disabled_by_default_and_never_deletes_disk_files() {
        let dir = tempfile::tempdir().unwrap();
        let core = test_core(dir.path()).await;

        let denied = core
            .handle(json!({"id": 1, "type": "mcp.list_downloads"}))
            .await;
        assert_eq!(denied["ok"], false);
        assert_eq!(denied["error"]["code"], "mcp_disabled");

        core.update_settings(&json!({"mcp": {"enabled": true}}))
            .unwrap();

        let bad_url = core
            .handle(json!({"id": 2, "type": "mcp.add_download", "url": "file:///etc/passwd"}))
            .await;
        assert_eq!(bad_url["ok"], false);
        assert_eq!(bad_url["error"]["code"], "bad_request");

        let disk_file = dir.path().join("kept.zip");
        std::fs::write(&disk_file, b"important").unwrap();
        let item = DownloadItem {
            id: "keep1".into(),
            url: "https://example.com/kept.zip".into(),
            file_name: "kept.zip".into(),
            save_dir: dir.path().to_path_buf(),
            size: Some(9),
            downloaded: 9,
            status: Status::Completed,
            finished_at: Some(1_700_000_000_000),
            ..Default::default()
        };
        core.0.db.upsert_download(&item).unwrap();
        core.0.state.lock().items.insert(item.id.clone(), item);

        let rejected_delete_files = core
            .handle(json!({
                "id": 3,
                "type": "mcp.remove_downloads",
                "ids": ["keep1"],
                "deleteFiles": true
            }))
            .await;
        assert_eq!(rejected_delete_files["ok"], false);
        assert!(disk_file.exists());

        let removed = core
            .handle(json!({
                "id": 4,
                "type": "mcp.remove_downloads",
                "ids": ["keep1"],
                "permanent": true
            }))
            .await;
        assert_eq!(removed["ok"], true);
        assert_eq!(removed["filesDeleted"], false);
        assert!(disk_file.exists());
        assert!(core.item("keep1").is_none());
    }
}
