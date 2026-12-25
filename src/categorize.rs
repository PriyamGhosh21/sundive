use crate::model::{Category, SiteRule, SiteRuleAction};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClassifiedActivity {
    pub app: String,
    pub project: Option<String>,
    pub domain: Option<String>,
    pub category: Category,
    pub rule_action: SiteRuleAction,
}

impl ClassifiedActivity {
    pub fn display_target(&self) -> String {
        if let Some(d) = &self.domain {
            d.clone()
        } else if let Some(p) = &self.project {
            format!("{} ({})", self.app, p)
        } else {
            self.app.clone()
        }
    }
}

/// Maps a raw process executable name and window title into privacy-safe metadata.
/// Never retains the raw window title, page path, or query string.
pub fn classify(exe_name: &str, window_title: &str, rules: &[SiteRule]) -> ClassifiedActivity {
    let exe_lower = exe_name.trim().to_ascii_lowercase();
    let app = friendly_app_name(&exe_lower, exe_name);
    let is_browser = is_browser_exe(&exe_lower);

    let domain = if is_browser {
        extract_domain_only(window_title)
    } else {
        None
    };

    let project = if !is_browser {
        extract_project_name(&exe_lower, window_title)
    } else {
        None
    };

    // Match user-configured rules first (domain, then app/exe).
    let mut matched_action = SiteRuleAction::Allow;
    let mut matched_category = None;

    for r in rules {
        let pat = r.pattern.trim().to_ascii_lowercase();
        if pat.is_empty() {
            continue;
        }
        let domain_hit = domain
            .as_deref()
            .map(|d| d == pat || d.ends_with(&format!(".{pat}")) || d.contains(&pat))
            .unwrap_or(false);
        let app_hit = app.to_ascii_lowercase().contains(&pat) || exe_lower.contains(&pat);
        if domain_hit || app_hit {
            matched_action = r.action;
            matched_category = r.category;
            break;
        }
    }

    let category = matched_category.unwrap_or_else(|| {
        if let Some(d) = domain.as_deref() {
            categorize_domain(d)
        } else {
            categorize_app(&exe_lower, &app)
        }
    });

    ClassifiedActivity {
        app,
        project,
        domain,
        category,
        rule_action: matched_action,
    }
}

fn is_browser_exe(exe_lower: &str) -> bool {
    matches!(
        exe_lower,
        "chrome.exe"
            | "msedge.exe"
            | "firefox.exe"
            | "brave.exe"
            | "arc.exe"
            | "opera.exe"
            | "vivaldi.exe"
            | "zen.exe"
            | "chromium.exe"
    )
}

fn friendly_app_name(exe_lower: &str, raw: &str) -> String {
    match exe_lower {
        "code.exe" => "VS Code".into(),
        "cursor.exe" => "Cursor".into(),
        "zed.exe" => "Zed".into(),
        "devenv.exe" => "Visual Studio".into(),
        "rustrover64.exe" => "RustRover".into(),
        "idea64.exe" => "IntelliJ IDEA".into(),
        "webstorm64.exe" => "WebStorm".into(),
        "pycharm64.exe" => "PyCharm".into(),
        "windowsterminal.exe" => "Terminal".into(),
        "powershell.exe" | "pwsh.exe" => "PowerShell".into(),
        "cmd.exe" => "Command Prompt".into(),
        "figma.exe" => "Figma".into(),
        "chrome.exe" => "Chrome".into(),
        "msedge.exe" => "Edge".into(),
        "firefox.exe" => "Firefox".into(),
        "brave.exe" => "Brave".into(),
        "arc.exe" => "Arc".into(),
        "opera.exe" => "Opera".into(),
        "vivaldi.exe" => "Vivaldi".into(),
        "slack.exe" => "Slack".into(),
        "discord.exe" => "Discord".into(),
        "teams.exe" | "ms-teams.exe" => "Teams".into(),
        "zoom.exe" => "Zoom".into(),
        "notion.exe" => "Notion".into(),
        "obsidian.exe" => "Obsidian".into(),
        "spotify.exe" => "Spotify".into(),
        "outlook.exe" | "olk.exe" => "Outlook".into(),
        "explorer.exe" => "Explorer".into(),
        "winword.exe" => "Word".into(),
        "excel.exe" => "Excel".into(),
        "powerpnt.exe" => "PowerPoint".into(),
        "notepad.exe" => "Notepad".into(),
        "antigravity.exe" => "Antigravity".into(),
        _ => {
            let trimmed = raw.strip_suffix(".exe").or_else(|| raw.strip_suffix(".EXE")).unwrap_or(raw);
            if trimmed.is_empty() {
                "Windows".into()
            } else {
                let mut chars = trimmed.chars();
                match chars.next() {
                    Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                    None => "Windows".into(),
                }
            }
        }
    }
}

/// Extracts only the high-level project/workspace name from known editor/design windows.
fn extract_project_name(exe_lower: &str, title: &str) -> Option<String> {
    let trimmed = title.trim();
    if trimmed.is_empty() {
        return None;
    }

    match exe_lower {
        "code.exe" | "cursor.exe" | "zed.exe" | "antigravity.exe" => {
            // Typical pattern: "file.rs - project-name - Visual Studio Code"
            let parts: Vec<&str> = trimmed
                .split(" — ")
                .flat_map(|s| s.split(" - "))
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .collect();
            if parts.len() >= 3 {
                let candidate = parts[parts.len() - 2];
                Some(sanitize_short(candidate))
            } else if parts.len() == 2 {
                Some(sanitize_short(parts[0]))
            } else {
                None
            }
        }
        "rustrover64.exe" | "idea64.exe" | "webstorm64.exe" | "pycharm64.exe" | "devenv.exe" => {
            let parts: Vec<&str> = trimmed
                .split(" – ")
                .flat_map(|s| s.split(" - "))
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .collect();
            parts.first().map(|s| sanitize_short(s))
        }
        "figma.exe" | "obsidian.exe" => {
            let parts: Vec<&str> = trimmed.split(" - ").map(str::trim).filter(|s| !s.is_empty()).collect();
            parts.first().map(|s| sanitize_short(s))
        }
        _ => None,
    }
}

fn sanitize_short(s: &str) -> String {
    let clean: String = s.chars().filter(|c| !c.is_control()).take(32).collect();
    clean.trim().to_string()
}

/// Maps browser window titles to a bare domain only (never storing page titles or URLs).
fn extract_domain_only(title: &str) -> Option<String> {
    let lower = title.to_ascii_lowercase();
    if lower.trim().is_empty() {
        return None;
    }

    const KNOWN_HINTS: &[(&str, &str)] = &[
        ("youtube", "youtube.com"),
        ("reddit", "reddit.com"),
        ("instagram", "instagram.com"),
        ("tiktok", "tiktok.com"),
        ("netflix", "netflix.com"),
        ("twitch", "twitch.tv"),
        ("hacker news", "news.ycombinator.com"),
        ("ycombinator", "news.ycombinator.com"),
        ("github", "github.com"),
        ("gitlab", "gitlab.com"),
        ("stackoverflow", "stackoverflow.com"),
        ("stack overflow", "stackoverflow.com"),
        ("docs.rs", "docs.rs"),
        ("crates.io", "crates.io"),
        ("rust-lang", "doc.rust-lang.org"),
        ("mdn web docs", "developer.mozilla.org"),
        ("figma", "figma.com"),
        ("linear", "linear.app"),
        ("notion", "notion.so"),
        ("chatgpt", "chatgpt.com"),
        ("claude", "claude.ai"),
        ("gemini", "gemini.google.com"),
        ("slack", "slack.com"),
        ("discord", "discord.com"),
        ("google meet", "meet.google.com"),
        ("google calendar", "calendar.google.com"),
        ("google docs", "docs.google.com"),
        ("google drive", "drive.google.com"),
        ("gmail", "mail.google.com"),
        ("outlook", "outlook.office.com"),
        ("zoom", "zoom.us"),
        ("twitter", "x.com"),
        (" / x ", "x.com"),
        (" - x -", "x.com"),
        ("on x:", "x.com"),
        ("wikipedia", "wikipedia.org"),
        ("linkedin", "linkedin.com"),
        ("vercel", "vercel.com"),
        ("supabase", "supabase.com"),
        ("dayglass", "dayglass.co"),
    ];

    for (needle, domain) in KNOWN_HINTS {
        if lower.contains(needle) {
            return Some((*domain).to_string());
        }
    }

    // Fallback: detect a literal bare domain token like "foo.dev" or "bar.com" without path.
    for raw_tok in lower.split(|c: char| c.is_whitespace() || matches!(c, '|' | '-' | '—' | ':' | '/' | '(' | ')' | '[' | ']')) {
        let tok = raw_tok.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '.' && c != '-');
        if is_plausible_domain(tok) {
            return Some(tok.to_string());
        }
    }

    None
}

fn is_plausible_domain(tok: &str) -> bool {
    if tok.len() < 5 || tok.len() > 48 || !tok.contains('.') {
        return false;
    }
    let Some((_left, tld)) = tok.rsplit_once('.') else {
        return false;
    };
    matches!(
        tld,
        "com" | "org" | "net" | "io" | "dev" | "co" | "app" | "ai" | "rs" | "so" | "tv" | "me" | "gov" | "edu"
    ) && tok.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
}

fn categorize_domain(domain: &str) -> Category {
    match domain {
        "github.com" | "gitlab.com" | "figma.com" | "linear.app" | "notion.so" | "docs.google.com"
        | "vercel.com" | "supabase.com" | "chatgpt.com" | "claude.ai" | "gemini.google.com" => {
            Category::DeepWork
        }
        "docs.rs" | "crates.io" | "doc.rust-lang.org" | "stackoverflow.com"
        | "developer.mozilla.org" | "wikipedia.org" | "news.ycombinator.com" => Category::Learning,
        "slack.com" | "discord.com" | "mail.google.com" | "outlook.office.com" => {
            Category::Communication
        }
        "meet.google.com" | "zoom.us" | "calendar.google.com" => Category::Meetings,
        "youtube.com" | "reddit.com" | "x.com" | "instagram.com" | "tiktok.com" | "netflix.com"
        | "twitch.tv" => Category::Distraction,
        _ => Category::Other,
    }
}

fn categorize_app(exe_lower: &str, _friendly: &str) -> Category {
    match exe_lower {
        "code.exe" | "cursor.exe" | "zed.exe" | "devenv.exe" | "rustrover64.exe" | "idea64.exe"
        | "webstorm64.exe" | "pycharm64.exe" | "windowsterminal.exe" | "pwsh.exe"
        | "powershell.exe" | "cmd.exe" | "figma.exe" | "antigravity.exe" | "winword.exe"
        | "excel.exe" | "powerpnt.exe" => Category::DeepWork,
        "obsidian.exe" | "notion.exe" | "sumatrapdf.exe" | "acrobat.exe" => Category::Learning,
        "slack.exe" | "discord.exe" | "outlook.exe" | "olk.exe" | "thunderbird.exe"
        | "telegram.exe" | "whatsapp.exe" => Category::Communication,
        "teams.exe" | "ms-teams.exe" | "zoom.exe" => Category::Meetings,
        "steam.exe" | "epicgameslauncher.exe" | "netflix.exe" => Category::Distraction,
        _ => Category::Other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::default_rules;

    #[test]
    fn extracts_project_without_full_title() {
        let res = classify("Code.exe", "main.rs - windows-dynamic-island - Visual Studio Code", &default_rules());
        assert_eq!(res.app, "VS Code");
        assert_eq!(res.project.as_deref(), Some("windows-dynamic-island"));
        assert_eq!(res.category, Category::DeepWork);
        assert_eq!(res.rule_action, SiteRuleAction::Allow);
    }

    #[test]
    fn extracts_domain_only_from_browser() {
        let res = classify(
            "msedge.exe",
            "How to build fast Rust GUIs - Secret Video Title - YouTube - Personal - Microsoft Edge",
            &default_rules(),
        );
        assert_eq!(res.app, "Edge");
        assert_eq!(res.domain.as_deref(), Some("youtube.com"));
        assert_eq!(res.category, Category::Distraction);
        assert_eq!(res.rule_action, SiteRuleAction::Remind);
    }

    #[test]
    fn honors_custom_rule_override() {
        let rules = vec![SiteRule {
            pattern: "youtube.com".into(),
            action: SiteRuleAction::Allow,
            category: Some(Category::Learning),
        }];
        let res = classify("chrome.exe", "Rust Conf - YouTube - Google Chrome", &rules);
        assert_eq!(res.category, Category::Learning);
        assert_eq!(res.rule_action, SiteRuleAction::Allow);
    }

    #[test]
    fn fallback_bare_domain_token() {
        let res = classify("chrome.exe", "API docs | stripe.com - Google Chrome", &[]);
        assert_eq!(res.domain.as_deref(), Some("stripe.com"));
    }
}
