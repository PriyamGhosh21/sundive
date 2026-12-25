//! `sundive connect <agent>`: adds the approval hooks to that agent's settings, and
//! `disconnect` takes them out again. Run by the user; the app never does this on its own.

use std::path::PathBuf;

use serde_json::{Value, json};

/// Event, matcher and how many seconds the agent should allow.
type Hook = (&'static str, Option<&'static str>, u32);

const CLAUDE: &[Hook] = &[
    ("PermissionRequest", Some("*"), 600),
    ("PreToolUse", Some("AskUserQuestion"), 600),
    ("PostToolUse", Some("*"), 10),
    ("UserPromptSubmit", None, 10),
    ("Stop", None, 10),
    ("SessionEnd", None, 10),
];

const CODEX: &[Hook] = &[
    ("PermissionRequest", Some("*"), 600),
    ("PostToolUse", Some("*"), 10),
    ("UserPromptSubmit", None, 10),
    ("Stop", None, 10),
];

fn settings_file(agent: &str) -> Option<(PathBuf, &'static [Hook])> {
    let home = PathBuf::from(std::env::var_os("USERPROFILE")?);
    let folder = |variable: &str, default: &str| std::env::var_os(variable).map_or_else(|| home.join(default), PathBuf::from);
    match agent {
        "claude" => Some((folder("CLAUDE_CONFIG_DIR", ".claude").join("settings.json"), CLAUDE)),
        "codex" => Some((folder("CODEX_HOME", ".codex").join("hooks.json"), CODEX)),
        _ => None,
    }
}

/// Removes our approval hooks, then adds them back when `add` gives the command to run.
fn edit(settings: &mut Value, agent: &str, events: &[Hook], add: Option<&str>) -> Result<(), String> {
    let root = settings.as_object_mut().ok_or("the settings file is not a JSON object")?;
    let hooks = root.entry("hooks").or_insert_with(|| json!({}));
    let hooks = hooks.as_object_mut().ok_or("\"hooks\" is not an object")?;
    let ours = |hook: &Value| {
        let command = hook["command"].as_str().unwrap_or_default();
        // Hooks added under the app's earlier name are ours too.
        (command.contains("sundive") || command.contains("dayglass-win")) && command.contains(&format!(" hook {agent}"))
    };
    for groups in hooks.values_mut().filter_map(Value::as_array_mut) {
        for group in groups.iter_mut() {
            if let Some(list) = group["hooks"].as_array_mut() {
                list.retain(|h| !ours(h));
            }
        }
        groups.retain(|g| g["hooks"].as_array().is_none_or(|l| !l.is_empty()));
    }
    if let Some(command) = add {
        for &(event, matcher, timeout) in events {
            let mut group = json!({ "hooks": [{ "type": "command", "command": command, "timeout": timeout }] });
            if let Some(matcher) = matcher {
                group["matcher"] = json!(matcher);
            }
            let groups = hooks.entry(event).or_insert_with(|| json!([]));
            groups.as_array_mut().ok_or_else(|| format!("\"{event}\" is not a list"))?.push(group);
        }
    }
    hooks.retain(|_, v| v.as_array().is_none_or(|a| !a.is_empty()));
    Ok(())
}

pub fn run(agent: &str, connect: bool) -> Result<String, String> {
    let (path, events) = settings_file(agent).ok_or("Use: sundive connect <claude|codex>")?;
    let existing = match std::fs::read_to_string(&path) {
        Ok(text) => Some(text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(format!("Couldn't read {}: {e}", path.display())),
    };
    // Never write over a file that cannot be read back.
    let mut settings: Value = match &existing {
        Some(text) => serde_json::from_str(text.trim_start_matches('\u{feff}'))
            .map_err(|e| format!("{} is not valid JSON, so it was left alone: {e}", path.display()))?,
        None => json!({}),
    };
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let command = format!("\"{}\" hook {agent}", exe.display().to_string().replace('\\', "/"));
    edit(&mut settings, agent, events, connect.then_some(&command))?;

    let backup = path.with_extension("json.before-dayglass-approvals");
    if let Some(text) = &existing
        && !backup.exists()
    {
        std::fs::write(&backup, text).map_err(|e| format!("Couldn't write the backup: {e}"))?;
    }
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    }
    let text = serde_json::to_string_pretty(&settings).map_err(|e| e.to_string())?;
    std::fs::write(&path, text + "\n").map_err(|e| format!("Couldn't write {}: {e}", path.display()))?;
    Ok(if connect {
        let trust = if agent == "codex" { " Open /hooks in Codex to trust them." } else { "" };
        format!("Connected. New {agent} sessions show permission prompts on the island.{trust}\nChanged {}", path.display())
    } else {
        format!("Disconnected. Removed the approval hooks from {}", path.display())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn connecting_keeps_other_hooks_and_disconnecting_restores_them() {
        let mine = json!({ "hooks": [{ "type": "command", "command": "\"C:/x/dayglass-win.exe\" agent done --hook" }] });
        let start = json!({ "model": "opus", "hooks": { "Stop": [mine] } });
        let mut settings = start.clone();
        let command = "\"C:/x/dayglass-win.exe\" hook claude";
        for _ in 0..2 {
            edit(&mut settings, "claude", CLAUDE, Some(command)).unwrap();
        }
        assert_eq!(settings["model"], "opus");
        assert_eq!(settings["hooks"]["Stop"].as_array().unwrap().len(), 2);
        assert_eq!(settings["hooks"]["PermissionRequest"].as_array().unwrap().len(), 1);
        // Connecting under the new name replaces the old entry rather than adding a second.
        edit(&mut settings, "claude", CLAUDE, Some("\"C:/x/sundive.exe\" hook claude")).unwrap();
        assert_eq!(settings["hooks"]["PermissionRequest"].as_array().unwrap().len(), 1);
        edit(&mut settings, "claude", CLAUDE, None).unwrap();
        assert_eq!(settings, start);
    }
}
