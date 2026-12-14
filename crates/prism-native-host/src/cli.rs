//! CLI subcommands for scripting ZeluxDL over its authenticated local IPC.

use crate::args::CliAction;
use crate::ipc::AppClient;
use crate::paths;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::time::Duration;

fn json_flag(cmd: &CliAction) -> bool {
    match cmd {
        CliAction::Add { json, .. }
        | CliAction::List { json, .. }
        | CliAction::Get { json, .. }
        | CliAction::Wait { json, .. }
        | CliAction::Pause { json, .. }
        | CliAction::Resume { json, .. }
        | CliAction::Remove { json, .. }
        | CliAction::Stats { json }
        | CliAction::Queues { json }
        | CliAction::Queue { json, .. }
        | CliAction::Limit { json, .. }
        | CliAction::Open { json } => *json,
    }
}

fn request_for(cmd: &CliAction) -> (Value, Duration) {
    match cmd {
        CliAction::Add {
            url,
            file_name,
            save_dir,
            category,
            queue_id,
            description,
            referer,
            start,
            ..
        } => (
            json!({
                "id": 1,
                "type": "mcp.add_download",
                "url": url,
                "fileName": file_name,
                "saveDir": save_dir,
                "category": category,
                "queueId": queue_id,
                "description": description,
                "referer": referer,
                "start": start,
            }),
            Duration::from_secs(20),
        ),
        CliAction::List {
            status,
            category,
            queue_id,
            search,
            limit,
            ..
        } => (
            json!({
                "id": 1,
                "type": "mcp.list_downloads",
                "status": status,
                "category": category,
                "queueId": queue_id,
                "search": search,
                "limit": limit,
            }),
            Duration::from_secs(20),
        ),
        CliAction::Get { id, .. } => (
            json!({"id": id, "type": "mcp.get_download"}),
            Duration::from_secs(20),
        ),
        CliAction::Wait {
            id, timeout_secs, ..
        } => {
            let secs = (*timeout_secs).clamp(1, 1800);
            (
                json!({"id": id, "type": "mcp.wait_for_download", "timeoutSecs": secs}),
                Duration::from_secs(secs + 10),
            )
        }
        CliAction::Pause { ids, all, .. } => (
            json!({"id": 1, "type": "mcp.pause_downloads", "ids": (!all).then_some(ids), "all": all}),
            Duration::from_secs(20),
        ),
        CliAction::Resume { ids, all, .. } => (
            json!({"id": 1, "type": "mcp.resume_downloads", "ids": (!all).then_some(ids), "all": all}),
            Duration::from_secs(20),
        ),
        CliAction::Remove { ids, permanent, .. } => (
            json!({"id": 1, "type": "mcp.remove_downloads", "ids": ids, "permanent": permanent}),
            Duration::from_secs(20),
        ),
        CliAction::Stats { .. } => (
            json!({"id": 1, "type": "mcp.get_statistics"}),
            Duration::from_secs(20),
        ),
        CliAction::Queues { .. } => (
            json!({"id": 1, "type": "mcp.list_queues"}),
            Duration::from_secs(20),
        ),
        CliAction::Queue { start, id, .. } => (
            json!({
                "id": id,
                "type": if *start { "mcp.start_queue" } else { "mcp.stop_queue" },
            }),
            Duration::from_secs(20),
        ),
        CliAction::Limit {
            enabled,
            bytes_per_sec,
            ..
        } => (
            json!({
                "id": 1,
                "type": "mcp.set_speed_limit",
                "enabled": enabled,
                "bytesPerSec": bytes_per_sec,
            }),
            Duration::from_secs(20),
        ),
        CliAction::Open { .. } => (
            json!({"id": 1, "type": "mcp.show_prism"}),
            Duration::from_secs(20),
        ),
    }
}

pub fn run(cmd: CliAction) -> i32 {
    let host_exe =
        std::env::current_exe().unwrap_or_else(|_| PathBuf::from(crate::HOST_BINARY_NAME));
    let client = AppClient::new(paths::ipc_file(), paths::app_executable(&host_exe));
    run_with_client(&client, cmd)
}

pub fn run_with_client(client: &AppClient, cmd: CliAction) -> i32 {
    let want_json = json_flag(&cmd);
    let (payload, timeout) = request_for(&cmd);

    let bytes = serde_json::to_vec(&payload).unwrap_or_default();
    let reply = match client.send(&bytes, timeout, true) {
        Ok(v) => v,
        Err((code, msg)) => {
            if want_json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(
                        &json!({"ok": false, "error": {"code": code, "message": msg}})
                    )
                    .unwrap_or_default()
                );
            } else {
                eprintln!("error ({code}): {msg}");
            }
            return 1;
        }
    };

    if reply.get("ok").and_then(Value::as_bool) != Some(true) {
        if want_json {
            println!(
                "{}",
                serde_json::to_string_pretty(&reply).unwrap_or_default()
            );
        } else {
            let msg = reply["error"]["message"]
                .as_str()
                .unwrap_or("request failed");
            eprintln!("error: {msg}");
        }
        return 1;
    }

    if want_json {
        println!(
            "{}",
            serde_json::to_string_pretty(&reply).unwrap_or_default()
        );
    } else {
        print_human(&cmd, &reply);
    }

    if let CliAction::Wait { .. } = &cmd {
        if reply.get("timedOut").and_then(Value::as_bool) == Some(true) {
            return 1;
        }
        if reply["item"]["status"].as_str() == Some("failed") {
            return 1;
        }
    }
    0
}

fn print_human(cmd: &CliAction, reply: &Value) {
    match cmd {
        CliAction::Add { .. } => {
            let it = &reply["item"];
            println!(
                "added {} ({})",
                it["id"].as_str().unwrap_or("-"),
                it["fileName"].as_str().unwrap_or("-")
            );
        }
        CliAction::List { .. } => {
            let items = reply["items"].as_array().map(Vec::as_slice).unwrap_or(&[]);
            if items.is_empty() {
                println!("No downloads.");
                return;
            }
            for it in items {
                println!(
                    "{}\t{}\t{}\t{}",
                    it["id"].as_str().unwrap_or("-"),
                    it["status"].as_str().unwrap_or("-"),
                    it["fileName"].as_str().unwrap_or("-"),
                    it["url"].as_str().unwrap_or("")
                );
            }
        }
        CliAction::Get { .. } | CliAction::Wait { .. } => {
            let it = &reply["item"];
            println!(
                "{} [{}] {}",
                it["id"].as_str().unwrap_or("-"),
                it["status"].as_str().unwrap_or("-"),
                it["path"].as_str().unwrap_or("")
            );
        }
        CliAction::Pause { .. } => {
            println!(
                "paused {} download(s)",
                reply["paused"].as_u64().unwrap_or(0)
            );
        }
        CliAction::Resume { .. } => {
            println!(
                "resumed {} download(s)",
                reply["resumed"].as_u64().unwrap_or(0)
            );
        }
        CliAction::Remove { .. } => {
            println!(
                "removed {} download(s) from list (files kept on disk)",
                reply["removed"].as_u64().unwrap_or(0)
            );
        }
        CliAction::Stats { .. } => {
            let s = &reply["statistics"];
            println!(
                "Today: {} files ({} B) | 7d: {} files ({} B) | 30d: {} files ({} B) | All: {} files ({} B)",
                s["today"]["files"].as_u64().unwrap_or(0),
                s["today"]["bytes"].as_u64().unwrap_or(0),
                s["last7Days"]["files"].as_u64().unwrap_or(0),
                s["last7Days"]["bytes"].as_u64().unwrap_or(0),
                s["last30Days"]["files"].as_u64().unwrap_or(0),
                s["last30Days"]["bytes"].as_u64().unwrap_or(0),
                s["allTime"]["files"].as_u64().unwrap_or(0),
                s["allTime"]["bytes"].as_u64().unwrap_or(0),
            );
        }
        CliAction::Queues { .. } => {
            for q in reply["queues"].as_array().map(Vec::as_slice).unwrap_or(&[]) {
                println!(
                    "{}\t{}\t{}",
                    q["id"].as_str().unwrap_or("-"),
                    if q["running"].as_bool() == Some(true) {
                        "running"
                    } else {
                        "stopped"
                    },
                    q["name"].as_str().unwrap_or("-")
                );
            }
        }
        CliAction::Queue { start, id, .. } => {
            println!("queue {id} {}", if *start { "started" } else { "stopped" });
        }
        CliAction::Limit { .. } => {
            let on = reply["enabled"].as_bool() == Some(true);
            let bps = reply["bytesPerSec"].as_u64().unwrap_or(0);
            if on {
                println!("speed limit: {bps} B/s");
            } else {
                println!("speed limit: off ({bps} B/s configured)");
            }
        }
        CliAction::Open { .. } => println!("ok"),
    }
}
