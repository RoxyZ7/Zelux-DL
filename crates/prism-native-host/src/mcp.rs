//! Stdio Model Context Protocol (MCP) JSON-RPC 2.0 server (`zeluxdl-native-host mcp`).
//!
//! Exposes the 13 ZeluxDL download tools to local AI clients while leaving the
//! running app responsible for the `settings.mcp.enabled` security gate and all
//! state mutations.

use crate::ipc::AppClient;
use crate::paths;
use serde_json::{Value, json};
use std::io::{self, BufRead, Write};
use std::path::PathBuf;
use std::time::Duration;

const PROTOCOL_VERSION: &str = "2024-11-05";

pub fn run() -> i32 {
    let host_exe =
        std::env::current_exe().unwrap_or_else(|_| PathBuf::from(crate::HOST_BINARY_NAME));
    let client = AppClient::new(paths::ipc_file(), paths::app_executable(&host_exe));
    let stdin = io::stdin();
    let stdout = io::stdout();
    run_stdio(&client, stdin.lock(), stdout.lock())
}

pub fn run_stdio<R: BufRead, W: Write>(client: &AppClient, reader: R, mut writer: W) -> i32 {
    for line in reader.lines() {
        let line = match line {
            Ok(l) => l,
            Err(_) => break,
        };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(resp) = handle_line(client, trimmed)
            && (serde_json::to_writer(&mut writer, &resp).is_err()
                || writer.write_all(b"\n").is_err()
                || writer.flush().is_err())
        {
            return 1;
        }
    }
    0
}

pub fn handle_line(client: &AppClient, line: &str) -> Option<Value> {
    let req: Value = match serde_json::from_str(line) {
        Ok(v) => v,
        Err(e) => {
            return Some(rpc_error(Value::Null, -32700, format!("parse error: {e}")));
        }
    };
    let id = req.get("id").cloned();
    let method = req.get("method").and_then(Value::as_str).unwrap_or("");
    // JSON-RPC notifications have no `id` and must not be answered.
    let id = id?;
    let params = req.get("params").cloned().unwrap_or_else(|| json!({}));

    let response = match method {
        "initialize" => rpc_ok(
            id,
            json!({
                "protocolVersion": PROTOCOL_VERSION,
                "capabilities": { "tools": {} },
                "serverInfo": {
                    "name": "zeluxdl",
                    "version": crate::VERSION,
                }
            }),
        ),
        "ping" => rpc_ok(id, json!({})),
        "tools/list" => rpc_ok(id, json!({ "tools": tool_definitions() })),
        "tools/call" => call_tool(client, id, &params),
        _ => rpc_error(id, -32601, format!("method not found: {method}")),
    };
    Some(response)
}

fn call_tool(client: &AppClient, id: Value, params: &Value) -> Value {
    let Some(name) = params.get("name").and_then(Value::as_str) else {
        return rpc_error(id, -32602, "missing tool name");
    };
    if !is_known_tool(name) {
        return rpc_error(id, -32602, format!("unknown tool: {name}"));
    }
    let mut payload = match params.get("arguments") {
        Some(Value::Object(map)) => map.clone(),
        Some(Value::Null) | None => serde_json::Map::new(),
        Some(_) => return rpc_error(id, -32602, "arguments must be a JSON object"),
    };
    payload.insert("type".into(), Value::String(format!("mcp.{name}")));

    let timeout = if name == "wait_for_download" {
        let secs = payload
            .get("timeoutSecs")
            .and_then(Value::as_u64)
            .unwrap_or(300)
            .clamp(1, 1800);
        Duration::from_secs(secs + 10)
    } else {
        Duration::from_secs(20)
    };

    let bytes = serde_json::to_vec(&Value::Object(payload)).unwrap_or_default();
    match client.send(&bytes, timeout, true) {
        Ok(reply) if reply.get("ok").and_then(Value::as_bool) == Some(true) => rpc_ok(
            id,
            json!({
                "content": [{
                    "type": "text",
                    "text": serde_json::to_string_pretty(&reply).unwrap_or_default(),
                }],
                "isError": false,
            }),
        ),
        Ok(reply) => {
            let msg = reply["error"]["message"]
                .as_str()
                .unwrap_or("request failed");
            rpc_ok(
                id,
                json!({
                    "content": [{ "type": "text", "text": msg }],
                    "isError": true,
                }),
            )
        }
        Err((code, msg)) => rpc_ok(
            id,
            json!({
                "content": [{ "type": "text", "text": format!("{code}: {msg}") }],
                "isError": true,
            }),
        ),
    }
}

fn rpc_ok(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn rpc_error(id: Value, code: i64, message: impl Into<String>) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": { "code": code, "message": message.into() }
    })
}

pub fn is_known_tool(name: &str) -> bool {
    matches!(
        name,
        "add_download"
            | "list_downloads"
            | "get_download"
            | "wait_for_download"
            | "pause_downloads"
            | "resume_downloads"
            | "remove_downloads"
            | "get_statistics"
            | "list_queues"
            | "start_queue"
            | "stop_queue"
            | "set_speed_limit"
            | "show_prism"
    )
}

pub fn tool_definitions() -> Vec<Value> {
    vec![
        tool(
            "add_download",
            "Add a download URL (http, https, ftp, ftps, or magnet) to ZeluxDL.",
            json!({
                "type": "object",
                "properties": {
                    "url": { "type": "string" },
                    "fileName": { "type": "string" },
                    "saveDir": { "type": "string" },
                    "category": { "type": "string" },
                    "queueId": { "type": "string" },
                    "description": { "type": "string" },
                    "referer": { "type": "string" },
                    "start": { "type": "boolean", "default": true }
                },
                "required": ["url"]
            }),
        ),
        tool(
            "list_downloads",
            "List downloads in ZeluxDL with optional status, category, queue, or search filters.",
            json!({
                "type": "object",
                "properties": {
                    "status": { "type": "string", "enum": ["all", "active", "queued", "completed", "failed", "paused", "idle", "trashed"] },
                    "category": { "type": "string" },
                    "queueId": { "type": "string" },
                    "search": { "type": "string" },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 500 }
                }
            }),
        ),
        tool(
            "get_download",
            "Get details and live progress for one download by ID.",
            json!({
                "type": "object",
                "properties": { "id": { "type": "string" } },
                "required": ["id"]
            }),
        ),
        tool(
            "wait_for_download",
            "Wait until a download finishes or fails (up to 1800 seconds / 30 minutes).",
            json!({
                "type": "object",
                "properties": {
                    "id": { "type": "string" },
                    "timeoutSecs": { "type": "integer", "minimum": 1, "maximum": 1800, "default": 300 }
                },
                "required": ["id"]
            }),
        ),
        tool(
            "pause_downloads",
            "Pause downloads by ID or pause all active downloads.",
            json!({
                "type": "object",
                "properties": {
                    "ids": { "type": "array", "items": { "type": "string" } },
                    "all": { "type": "boolean" }
                }
            }),
        ),
        tool(
            "resume_downloads",
            "Resume downloads by ID or resume all paused/failed downloads.",
            json!({
                "type": "object",
                "properties": {
                    "ids": { "type": "array", "items": { "type": "string" } },
                    "all": { "type": "boolean" }
                }
            }),
        ),
        tool(
            "remove_downloads",
            "Remove downloads from the ZeluxDL list or move them to Trash. Never deletes files on disk.",
            json!({
                "type": "object",
                "properties": {
                    "ids": { "type": "array", "items": { "type": "string" }, "minItems": 1 },
                    "permanent": { "type": "boolean", "default": false }
                },
                "required": ["ids"]
            }),
        ),
        tool(
            "get_statistics",
            "Get download statistics (today, 7 days, 30 days, all time, daily history, top sites, top categories).",
            json!({ "type": "object", "properties": {} }),
        ),
        tool(
            "list_queues",
            "List download queues and their schedule/running state.",
            json!({ "type": "object", "properties": {} }),
        ),
        tool(
            "start_queue",
            "Start a download queue (defaults to 'main').",
            json!({
                "type": "object",
                "properties": { "id": { "type": "string", "default": "main" } }
            }),
        ),
        tool(
            "stop_queue",
            "Stop a download queue (defaults to 'main').",
            json!({
                "type": "object",
                "properties": { "id": { "type": "string", "default": "main" } }
            }),
        ),
        tool(
            "set_speed_limit",
            "Enable/disable the global speed limiter or change its limit in bytes per second.",
            json!({
                "type": "object",
                "properties": {
                    "enabled": { "type": "boolean" },
                    "bytesPerSec": { "type": "integer", "minimum": 0 }
                }
            }),
        ),
        tool(
            "show_prism",
            "Bring the ZeluxDL main window to the foreground.",
            json!({ "type": "object", "properties": {} }),
        ),
    ]
}

fn tool(name: &str, description: &str, input_schema: Value) -> Value {
    json!({
        "name": name,
        "description": description,
        "inputSchema": input_schema,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn lists_all_13_tools_and_ignores_notifications() {
        let client = AppClient::new(None, PathBuf::from("nonexistent.exe"));
        let input = concat!(
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
            "\n",
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
            "\n",
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
            "\n"
        );
        let mut out = Vec::new();
        let code = run_stdio(&client, Cursor::new(input), &mut out);
        assert_eq!(code, 0);
        let lines: Vec<Value> = String::from_utf8(out)
            .unwrap()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0]["result"]["serverInfo"]["name"], "zeluxdl");
        let tools = lines[1]["result"]["tools"].as_array().unwrap();
        assert_eq!(tools.len(), 13);
        let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
        for expected in [
            "add_download",
            "list_downloads",
            "get_download",
            "wait_for_download",
            "pause_downloads",
            "resume_downloads",
            "remove_downloads",
            "get_statistics",
            "list_queues",
            "start_queue",
            "stop_queue",
            "set_speed_limit",
            "show_prism",
        ] {
            assert!(names.contains(&expected), "missing {expected}");
        }
    }
}
