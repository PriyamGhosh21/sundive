//! `sundive mcp`: lets an AI tool drive Sundive over the Model Context Protocol.
//!
//! The tools cover the timer, the island and playback. There is deliberately none that answers a
//! permission prompt, reads the clipboard, runs a program or changes settings.

use std::io::{BufRead, Write};

use serde_json::{Value, json};

use crate::ipc::IpcCommand;

fn tool(name: &str, description: &str, properties: Value, required: &[&str]) -> Value {
    json!({ "name": name, "description": description,
        "inputSchema": { "type": "object", "properties": properties, "required": required } })
}

fn tools() -> Value {
    let none = || json!({});
    json!([
        tool("get_status", "Focus session, open view, AI agents at work and whether music plays.", none(), &[]),
        tool("start_focus", "Start a focus session.", json!({
            "minutes": { "type": "integer", "minimum": 1, "maximum": 180 },
            "task": { "type": "string", "maxLength": 48 } }), &["minutes"]),
        tool("pause_or_resume_focus", "Pause or resume the running session.", none(), &[]),
        tool("finish_focus", "End the running session.", none(), &[]),
        tool("show_card", "Open the island on one of its cards.", json!({
            "card": { "type": "string",
                "enum": ["timer", "clock", "controls", "calendar", "clipboard", "music", "weather", "system", "agents", "ask", "size"] } }), &["card"]),
        tool("show_message", "Show the person a short message on the island.", json!({
            "title": { "type": "string", "maxLength": 80 },
            "detail": { "type": "string", "maxLength": 160 } }), &["title"]),
        tool("set_volume", "Set the system volume.", json!({
            "percent": { "type": "integer", "minimum": 0, "maximum": 100 } }), &["percent"]),
        tool("control_media", "Control whatever is playing.", json!({
            "action": { "type": "string", "enum": ["play_pause", "next", "previous"] } }), &["action"]),
    ])
}

fn command(name: &str, args: &Value) -> Option<IpcCommand> {
    let text = |key: &str, most: usize| args[key].as_str().map(|s| s.chars().take(most).collect::<String>());
    let number = |key: &str, low: u64, high: u64| args[key].as_u64().filter(|n| (low..=high).contains(n));
    Some(match name {
        "get_status" => IpcCommand::Status,
        "start_focus" => IpcCommand::FocusStart { minutes: number("minutes", 1, 180)? as u32, task: text("task", 48) },
        "pause_or_resume_focus" => IpcCommand::FocusToggle,
        "finish_focus" => IpcCommand::FocusStop,
        "show_card" => IpcCommand::ShowCard { card: text("card", 20)? },
        "show_message" => IpcCommand::Notify { title: text("title", 80)?, detail: text("detail", 160).unwrap_or_default() },
        "set_volume" => IpcCommand::Volume { percent: number("percent", 0, 100)? as u8 },
        "control_media" => IpcCommand::Media { action: text("action", 12)? },
        _ => return None,
    })
}

/// What the app says, without which window or site is in front.
fn private(reply: &str) -> String {
    let Ok(mut value) = serde_json::from_str::<Value>(reply) else { return reply.to_string() };
    if let Some(map) = value.as_object_mut() {
        map.retain(|key, _| key != "current_activity");
    }
    value.to_string()
}

/// The reply to one message; notifications get none.
fn respond(message: &Value, send: &dyn Fn(&IpcCommand) -> Result<String, String>) -> Option<Value> {
    let id = message.get("id")?.clone();
    let method = message["method"].as_str()?;
    let params = &message["params"];
    let result = match method {
        "initialize" => json!({
            "protocolVersion": params["protocolVersion"].as_str().unwrap_or("2025-06-18"),
            "capabilities": { "tools": {} },
            "serverInfo": { "name": "sundive", "version": env!("CARGO_PKG_VERSION") }
        }),
        "ping" => json!({}),
        "tools/list" => json!({ "tools": tools() }),
        "tools/call" => {
            let name = params["name"].as_str().unwrap_or_default();
            let outcome = command(name, &params["arguments"])
                .ok_or_else(|| "Unknown tool or a missing or out-of-range argument".to_string())
                .and_then(|c| send(&c));
            let (text, failed) = match outcome {
                Ok(reply) => (private(&reply), false),
                Err(why) => (why, true),
            };
            json!({ "content": [{ "type": "text", "text": text }], "isError": failed })
        }
        _ => return Some(json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32601, "message": "Unknown method" } })),
    };
    Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }))
}

pub fn serve() {
    let mut out = std::io::stdout().lock();
    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
        let Ok(message) = serde_json::from_str::<Value>(&line) else { continue };
        if let Some(reply) = respond(&message, &crate::ipc::send_cli_command) {
            if writeln!(out, "{reply}").and_then(|_| out.flush()).is_err() {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tools_map_to_commands_and_keep_activity_private() {
        let send = |c: &IpcCommand| {
            Ok(match c {
                IpcCommand::Status => r#"{"ok":true,"current_activity":"secret.example"}"#.to_string(),
                _ => serde_json::to_string(c).unwrap(),
            })
        };
        let call = |name: &str, arguments: Value| {
            let message = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": name, "arguments": arguments } });
            respond(&message, &send).unwrap()["result"].clone()
        };
        let status = call("get_status", json!({}));
        assert!(!status["content"][0]["text"].as_str().unwrap().contains("secret"));
        assert_eq!(call("set_volume", json!({ "percent": 30 }))["isError"], false);
        assert_eq!(call("set_volume", json!({ "percent": 300 }))["isError"], true);
        assert_eq!(call("run_program", json!({}))["isError"], true);
        assert!(respond(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }), &send).is_none());
        for listed in tools().as_array().unwrap() {
            let name = listed["name"].as_str().unwrap();
            assert!(!name.contains("allow") && !name.contains("approve") && !name.contains("answer"));
        }
    }
}
