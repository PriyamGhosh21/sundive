//! Talking to the model over HTTPS, and keeping the user's API key.
//!
//! Three wire formats: Claude's Messages API, Ollama's own chat API, and the chat-completions
//! form that OpenAI, OpenRouter, Gemini, NVIDIA NIM, LM Studio and others speak. The key lives in Windows
//! Credential Manager, filed with the address it was entered for, and is only ever sent
//! back to that address.

use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use windows::Foundation::Uri;
use windows::Storage::Streams::UnicodeEncoding;
use windows::Web::Http::Filters::HttpBaseProtocolFilter;
use windows::Web::Http::{HttpClient, HttpMethod, HttpRequestMessage, HttpStringContent};
use windows::Win32::Security::Credentials::{
    CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW, CredDeleteW, CredFree, CredReadW, CredWriteW,
};
use windows::core::{HSTRING, PWSTR};

const TARGET: &str = "DayGlassWin/screen-control";
const LONGEST: Duration = Duration::from_secs(180);
/// A model on a laptop can take minutes: loading it, then reading a screen of pixels.
const LONGEST_LOCAL: Duration = Duration::from_secs(600);
/// Room for the screen, the instructions and the last few steps; Ollama's own 4096 is not.
const OLLAMA_CONTEXT: u32 = 8192;
const NIM_TOKENS: u32 = 4096;
/// A small model can ramble on until it fills its context; a reply is a few lines.
const OLLAMA_TOKENS: u32 = 600;
/// Small models follow one worked example far better than a rule.
const EXAMPLE: &str = "\n\nExample. Task: Open Paint. The screenshot shows the desktop. Your whole reply:\n\
    press win\ntype \"paint\"\npress enter\n\nReply done only when the screenshot already shows the task finished.";
/// Claude needs a cap, and its thinking counts toward it.
const MOST_TOKENS: u32 = 8000;

/// Where the model is.
#[derive(Debug, Clone, PartialEq)]
pub struct Endpoint {
    pub url: String,
    pub model: String,
}

/// `scheme://host[:port]` of an address the pilot may talk to: HTTPS, or a model on this PC.
pub fn origin(url: &str) -> Result<String, String> {
    let bad = "The model address must start with https://, or http:// for a model on this PC";
    let uri: http::Uri = url.trim().parse().map_err(|_| bad.to_string())?;
    let (Some(scheme), Some(authority)) = (uri.scheme_str(), uri.authority()) else { return Err(bad.to_string()) };
    let authority = authority.as_str().to_ascii_lowercase();
    if authority.contains('@') {
        return Err("The model address must not hold a user name or password".to_string());
    }
    let host = uri.host().unwrap_or_default().to_ascii_lowercase();
    let local = matches!(host.as_str(), "localhost" | "127.0.0.1" | "[::1]");
    match scheme {
        "https" => Ok(format!("https://{authority}")),
        "http" if local => Ok(format!("http://{authority}")),
        _ => Err(bad.to_string()),
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// Saves the key for one address. An empty key removes it.
pub fn store_key(url: &str, key: &str) -> Result<(), String> {
    let mut target = wide(TARGET);
    if key.trim().is_empty() {
        // SAFETY: the name is null-terminated and outlives the call. Nothing to delete is fine.
        let _ = unsafe { CredDeleteW(PWSTR(target.as_mut_ptr()), CRED_TYPE_GENERIC, None) };
        return Ok(());
    }
    let mut user = wide(&origin(url)?);
    let mut secret = key.trim().as_bytes().to_vec();
    let credential = CREDENTIALW {
        Type: CRED_TYPE_GENERIC,
        TargetName: PWSTR(target.as_mut_ptr()),
        UserName: PWSTR(user.as_mut_ptr()),
        CredentialBlobSize: secret.len() as u32,
        CredentialBlob: secret.as_mut_ptr(),
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        ..Default::default()
    };
    // SAFETY: every pointer in the record refers to a buffer that outlives the call.
    unsafe { CredWriteW(&credential, 0) }.map_err(|e| format!("Windows would not save the key: {e}"))
}

/// The saved address and key.
fn saved() -> Option<(String, String)> {
    let target = wide(TARGET);
    let mut record: *mut CREDENTIALW = std::ptr::null_mut();
    // SAFETY: CredReadW fills `record`, which is read and then freed once.
    unsafe {
        CredReadW(windows::core::PCWSTR(target.as_ptr()), CRED_TYPE_GENERIC, None, &mut record).ok()?;
        let c = &*record;
        let user = c.UserName.to_string().unwrap_or_default();
        let secret = std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize);
        let key = String::from_utf8_lossy(secret).into_owned();
        CredFree(record.cast());
        Some((user, key))
    }
}

/// Whether a key is saved for this address.
pub fn has_key(url: &str) -> bool {
    origin(url).is_ok_and(|o| saved().is_some_and(|(at, _)| at == o))
}

pub(super) fn base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = chunk.iter().enumerate().fold(0u32, |n, (i, &b)| n | u32::from(b) << (16 - 8 * i));
        for i in 0..4 {
            out.push(if i <= chunk.len() { LETTERS[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Wire {
    Claude,
    Ollama,
    Nim,
    Chat,
}

fn wire(origin: &str) -> Wire {
    if origin == "https://api.anthropic.com" {
        Wire::Claude
    } else if origin == "https://integrate.api.nvidia.com" {
        Wire::Nim
    } else if origin.starts_with("http://") && origin.ends_with(":11434") {
        Wire::Ollama
    } else {
        Wire::Chat
    }
}

/// Whether enough is set to run a task. A command-line tool and a server on this PC can
/// choose the model themselves; a service on the internet has to be told.
pub fn ready(url: &str, model: &str) -> bool {
    let url = url.trim();
    !url.is_empty()
        && (url.starts_with("cli:") || !model.trim().is_empty() || origin(url).is_ok_and(|o| o.starts_with("http://")))
}

/// The request body. Only the newest screenshot is sent; earlier turns keep their words.
fn body(wire: Wire, model: &str, system: &str, task: &str, past: &[(String, String)], report: &str, image: &str) -> Value {
    let opening = |report: &str, first: bool| {
        if first && !report.starts_with("Task: ") { format!("Task: {task}\n{report}") } else { report.to_string() }
    };
    let mut messages = Vec::new();
    for (i, (said, reply)) in past.iter().enumerate() {
        messages.push(json!({ "role": "user", "content": opening(said, i == 0) }));
        messages.push(json!({ "role": "assistant", "content": reply }));
    }
    let words = opening(report, past.is_empty());
    let url = || format!("data:image/jpeg;base64,{image}");
    messages.push(match wire {
        Wire::Claude => json!({ "role": "user", "content": [
            { "type": "image", "source": { "type": "base64", "media_type": "image/jpeg", "data": image } },
            { "type": "text", "text": words },
        ] }),
        Wire::Ollama => json!({ "role": "user", "content": words, "images": [image] }),
        Wire::Nim | Wire::Chat => json!({ "role": "user", "content": [
            { "type": "image_url", "image_url": { "url": url() } },
            { "type": "text", "text": words },
        ] }),
    });
    // Ollama's "think": false does not stop Qwen 3 thinking, which on a PC takes minutes.
    // Beginning its answer with a finished thought does.
    if wire == Wire::Ollama && model.to_ascii_lowercase().contains("qwen3") {
        messages.push(json!({ "role": "assistant", "content": "<think>\n\n</think>\n\n" }));
    }
    if wire != Wire::Claude {
        let system = if wire == Wire::Ollama { format!("{system}{EXAMPLE}") } else { system.to_string() };
        messages.insert(0, json!({ "role": "system", "content": system }));
    }
    match wire {
        Wire::Claude => json!({ "model": model, "max_tokens": MOST_TOKENS, "system": system, "messages": messages }),
        // Thinking would multiply the wait on a PC, for a reply of a line or two.
        Wire::Ollama => json!({
            "model": model, "messages": messages, "stream": false, "think": false, "keep_alive": "10m",
            "options": { "num_ctx": OLLAMA_CONTEXT, "num_predict": OLLAMA_TOKENS, "temperature": 0 },
        }),
        Wire::Nim => json!({ "model": model, "max_tokens": NIM_TOKENS, "messages": messages }),
        Wire::Chat => json!({ "model": model, "messages": messages }),
    }
}

/// The model's words, or why there are none.
fn reply_of(wire: Wire, status: i32, text: &str) -> Result<String, String> {
    let v: Value = serde_json::from_str(text).unwrap_or(Value::Null);
    if !(200..300).contains(&status) {
        let why = [&v["error"]["message"], &v["error"], &v["detail"], &v["message"], &v["title"]]
            .into_iter()
            .find_map(Value::as_str)
            .unwrap_or("no reason given");
        let why: String = why.chars().take(200).collect();
        return Err(format!("The AI service said {status}: {why}"));
    }
    let parts = |content: &Value| -> String {
        content
            .as_array()
            .map(|a| a.iter().filter(|p| p["type"] == "text").filter_map(|p| p["text"].as_str()).collect::<Vec<_>>().join("\n"))
            .unwrap_or_default()
    };
    let said = |content: &Value| content.as_str().map_or_else(|| parts(content), str::to_string);
    let words = match wire {
        Wire::Claude => {
            if v["stop_reason"] == "refusal" {
                return Err("The model declined this task".to_string());
            }
            parts(&v["content"])
        }
        Wire::Ollama => said(&v["message"]["content"]),
        Wire::Nim | Wire::Chat => said(&v["choices"][0]["message"]["content"]),
    };
    if words.trim().is_empty() && v["done_reason"] == "length" {
        return Err("The model ran on without answering. Try a larger model".to_string());
    }
    // Some models write their thinking into the reply.
    let words = words.rsplit("</think>").next().unwrap_or_default();
    if words.trim().is_empty() {
        Err("The AI service sent an empty reply".to_string())
    } else {
        Ok(words.trim().to_string())
    }
}

/// Sends a request and waits, giving up as soon as `stopped` says so. Redirects are not
/// followed, so the key cannot be forwarded elsewhere.
fn send(url: &str, headers: &[(&str, String)], body: Option<&str>, stopped: &dyn Fn() -> bool) -> Result<(i32, String), String> {
    let local = url.starts_with("http://");
    let fail = move |e: windows::core::Error| {
        let hint = if local { ". Is the model server on this PC running?" } else { "" };
        format!("Couldn't reach the AI service: {}{hint}", e.message().trim())
    };
    let filter = HttpBaseProtocolFilter::new().map_err(fail)?;
    filter.SetAllowAutoRedirect(false).map_err(fail)?;
    let client = HttpClient::Create(&filter).map_err(fail)?;
    let uri = Uri::CreateUri(&HSTRING::from(url)).map_err(fail)?;
    let method = if body.is_some() { HttpMethod::Post() } else { HttpMethod::Get() };
    let request = HttpRequestMessage::Create(&method.map_err(fail)?, &uri).map_err(fail)?;
    if let Some(body) = body {
        let content = HttpStringContent::CreateFromStringWithEncodingAndMediaType(
            &HSTRING::from(body),
            UnicodeEncoding::Utf8,
            &HSTRING::from("application/json"),
        )
        .map_err(fail)?;
        request.SetContent(&content).map_err(fail)?;
    }
    for (name, value) in headers {
        let added = request
            .Headers()
            .and_then(|h| h.TryAppendWithoutValidation(&HSTRING::from(*name), &HSTRING::from(value.as_str())))
            .map_err(fail)?;
        if !added {
            return Err(format!("Windows would not send the {name} header"));
        }
    }
    let sending = client.SendRequestAsync(&request).map_err(fail)?;
    let (done, finished) = channel();
    sending
        .when(move |response| {
            let answer = response.and_then(|r| {
                let status = r.StatusCode()?.0;
                Ok((status, r.Content()?.ReadAsStringAsync()?.join()?.to_string()))
            });
            let _ = done.send(answer);
        })
        .map_err(fail)?;
    let (began, longest) = (Instant::now(), if local { LONGEST_LOCAL } else { LONGEST });
    loop {
        match finished.recv_timeout(Duration::from_millis(100)) {
            Ok(answer) => return answer.map_err(fail),
            Err(RecvTimeoutError::Disconnected) => return Err("Couldn't reach the AI service".to_string()),
            Err(RecvTimeoutError::Timeout) => {}
        }
        if stopped() || began.elapsed() > longest {
            let _ = sending.Cancel();
            return Err(if stopped() { "Stopped" } else { "The AI service did not answer in time" }.to_string());
        }
    }
}

/// The model to use when none is named and the server is on this PC: for Ollama, the first
/// installed one that can see pictures.
fn choose(wire: Wire, at: &str, base: &str, sees: bool, stopped: &dyn Fn() -> bool) -> Result<String, String> {
    let read = |(status, text): (i32, String)| {
        let v: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        if (200..300).contains(&status) { Ok(v) } else { Err(format!("The model server said {status}")) }
    };
    if wire != Wire::Ollama {
        let listed = read(send(&format!("{base}/models"), &[], None, stopped)?)?;
        return listed["data"][0]["id"].as_str().map(str::to_string).ok_or("Name a model in Settings".to_string());
    }
    let listed = read(send(&format!("{at}/api/tags"), &[], None, stopped)?)?;
    for name in listed["models"].as_array().into_iter().flatten().filter_map(|m| m["name"].as_str()) {
        if !sees {
            return Ok(name.to_string());
        }
        let ask = json!({ "model": name }).to_string();
        // A model still downloading is listed but cannot be described yet.
        let Ok(shown) = send(&format!("{at}/api/show"), &[], Some(&ask), stopped).and_then(read) else { continue };
        if shown["capabilities"].as_array().is_some_and(|c| c.iter().any(|c| c == "vision")) {
            return Ok(name.to_string());
        }
    }
    Err(match sees {
        true => "Ollama has no model that can see pictures. Run: ollama pull qwen3-vl:2b",
        false => "Ollama has no model installed. Run: ollama pull qwen3-vl:2b",
    }
    .to_string())
}

/// Where a request goes and what goes with it.
struct Call {
    wire: Wire,
    at: String,
    base: String,
    url: String,
    headers: Vec<(&'static str, String)>,
}

fn call(endpoint: &Endpoint) -> Result<Call, String> {
    let at = origin(&endpoint.url)?;
    let wire = wire(&at);
    let base = endpoint.url.trim().trim_end_matches('/').to_string();
    let url = match wire {
        Wire::Claude => format!("{base}/messages"),
        Wire::Ollama => format!("{at}/api/chat"),
        Wire::Nim | Wire::Chat => format!("{base}/chat/completions"),
    };
    let key = saved().filter(|(saved_at, _)| *saved_at == at).map(|(_, key)| key);
    let mut headers: Vec<(&str, String)> = Vec::new();
    if wire == Wire::Claude {
        let key = key.ok_or("Add your Claude API key in Settings")?;
        headers.push(("x-api-key", key));
        headers.push(("anthropic-version", "2026-10-21".to_string()));
    } else if let Some(key) = key {
        headers.push(("Authorization", format!("Bearer {key}")));
    } else if wire == Wire::Nim {
        return Err("Add your NVIDIA API key in Settings (from build.nvidia.com)".to_string());
    }
    Ok(Call { wire, at, base, url, headers })
}

/// Room for a meeting's words and for the notes made of them.
const OLLAMA_WORDS_TOKENS: u32 = 1500;

/// A request made of words only.
fn words_body(wire: Wire, model: &str, system: &str, text: &str) -> Value {
    let mut messages = vec![json!({ "role": "user", "content": text })];
    if wire == Wire::Ollama && model.to_ascii_lowercase().contains("qwen3") {
        messages.push(json!({ "role": "assistant", "content": "<think>\n\n</think>\n\n" }));
    }
    if wire != Wire::Claude {
        messages.insert(0, json!({ "role": "system", "content": system }));
    }
    match wire {
        Wire::Claude => json!({ "model": model, "max_tokens": MOST_TOKENS, "system": system, "messages": messages }),
        Wire::Ollama => json!({
            "model": model, "messages": messages, "stream": false, "think": false, "keep_alive": "10m",
            "options": { "num_ctx": OLLAMA_CONTEXT, "num_predict": OLLAMA_WORDS_TOKENS, "temperature": 0 },
        }),
        Wire::Nim => json!({ "model": model, "max_tokens": NIM_TOKENS, "messages": messages }),
        Wire::Chat => json!({ "model": model, "messages": messages }),
    }
}

/// Sends words and returns the model's words; no picture goes with them.
pub fn ask_words(endpoint: &Endpoint, system: &str, text: &str, stopped: &dyn Fn() -> bool) -> Result<String, String> {
    let call = call(endpoint)?;
    let model = match endpoint.model.trim() {
        "" => choose(call.wire, &call.at, &call.base, false, stopped)?,
        named => named.to_string(),
    };
    let body = words_body(call.wire, &model, system, text).to_string();
    let (status, reply) = send(&call.url, &call.headers, Some(&body), stopped)?;
    reply_of(call.wire, status, &reply)
}

/// Sends the screenshot and what happened, and returns the model's commands.
pub fn ask(
    endpoint: &Endpoint,
    system: &str,
    task: &str,
    past: &[(String, String)],
    report: &str,
    jpeg: &[u8],
    stopped: &dyn Fn() -> bool,
) -> Result<String, String> {
    let Call { wire, at, base, url, headers } = call(endpoint)?;
    let model = match endpoint.model.trim() {
        "" => choose(wire, &at, &base, true, stopped)?,
        named => named.to_string(),
    };
    let body = body(wire, &model, system, task, past, report, &base64(jpeg)).to_string();
    let (status, text) = send(&url, &headers, Some(&body), stopped)?;
    reply_of(wire, status, &text)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Asks the Ollama on this PC about a picture, choosing the model itself. `PILOT_PICTURE`
    /// is a JPEG holding a "Save" button.
    #[test]
    #[ignore = "needs Ollama and a model that can see"]
    fn ollama_reads_the_picture() {
        let jpeg = std::fs::read(std::env::var("PILOT_PICTURE").expect("set PILOT_PICTURE")).unwrap();
        let endpoint = Endpoint { url: "http://localhost:11434/v1".into(), model: String::new() };
        for task in ["Click the Save button", "Open Notepad and type hello", "Open the calculator"] {
            let began = Instant::now();
            let reply = ask(&endpoint, super::super::INSTRUCTIONS, task, &[], &format!("Task: {task}"), &jpeg, &|| false);
            println!("[{:.1?}] {task}: {reply:?}", began.elapsed());
        }
    }

    /// Asks NVIDIA about a picture. `NIM_API_KEY` is used for this run only and not stored;
    /// `PILOT_PICTURE` leaves this PC, so give it a drawn one.
    #[test]
    #[ignore = "needs an NVIDIA API key"]
    fn nim_reads_the_picture() {
        let jpeg = std::fs::read(std::env::var("PILOT_PICTURE").expect("set PILOT_PICTURE")).unwrap();
        let key = std::env::var("NIM_API_KEY").expect("set NIM_API_KEY");
        let model = std::env::var("NIM_MODEL").unwrap_or_else(|_| "nvidia/nemotron-3.5-super-vl-120b-a12b".into());
        let headers = [("Authorization", format!("Bearer {}", key.trim()))];
        for task in ["Click the Save button", "Open Notepad and type hello"] {
            let began = Instant::now();
            let sent = body(Wire::Nim, &model, super::super::INSTRUCTIONS, task, &[], &format!("Task: {task}"), &base64(&jpeg));
            let reply = send("https://integrate.api.nvidia.com/v1/chat/completions", &headers, Some(&sent.to_string()), &|| false)
                .and_then(|(status, text)| reply_of(Wire::Nim, status, &text));
            println!("[{:.1?}] {task}: {reply:?}", began.elapsed());
        }
    }

    #[test]
    #[ignore = "writes to Windows Credential Manager"]
    fn a_saved_key_belongs_to_the_address_it_was_saved_for() {
        // Never over a key the user has saved.
        assert!(saved().is_none(), "a key is already saved; leaving it alone");
        let url = "http://localhost:9/v1";
        store_key(url, " made-up-value ").unwrap();
        let held = saved();
        let (same, other) = (has_key("http://localhost:9/other"), has_key("https://example.com/v1"));
        store_key(url, "").unwrap();
        assert_eq!(held, Some(("http://localhost:9".to_string(), "made-up-value".to_string())));
        assert!(same && !other);
        assert!(saved().is_none());
    }

    #[test]
    fn only_https_or_this_pc() {
        assert_eq!(origin("https://api.anthropic.com/v1").unwrap(), "https://api.anthropic.com");
        assert_eq!(origin("http://localhost:11434/v1").unwrap(), "http://localhost:11434");
        assert!(origin("http://example.com/v1").is_err());
        assert!(origin("https://user:pw@example.com/v1").is_err());
        assert!(origin("ftp://example.com").is_err());
        assert!(origin("").is_err());
    }

    #[test]
    fn each_service_is_spoken_to_in_its_own_way() {
        assert_eq!(wire("http://localhost:11434"), Wire::Ollama);
        assert_eq!(wire("http://localhost:1234"), Wire::Chat);
        assert_eq!(wire("https://integrate.api.nvidia.com"), Wire::Nim);
        let ollama = body(Wire::Ollama, "m", "rules", "open notes", &[], "Task: open notes", "AAAA");
        assert_eq!(ollama["messages"][1]["images"][0], "AAAA");
        assert_eq!((ollama["think"].clone(), ollama["options"]["num_ctx"].clone()), (json!(false), json!(8192)));
        let qwen = body(Wire::Ollama, "qwen3-vl:2b", "rules", "open notes", &[], "Task: open notes", "AAAA");
        assert_eq!(qwen["messages"][2]["role"], "assistant");
        assert_eq!(ollama["messages"].as_array().unwrap().len(), 2);
        let cut = r#"{"message":{"content":"","thinking":"hm"},"done_reason":"length"}"#;
        assert!(reply_of(Wire::Ollama, 200, cut).unwrap_err().contains("ran on"));
        let nim = body(Wire::Nim, "m", "rules", "open notes", &[], "Task: open notes", "AAAA");
        assert_eq!(nim["max_tokens"], 4096);
        let ok = r#"{"message":{"role":"assistant","content":"press win"},"done":true}"#;
        assert_eq!(reply_of(Wire::Ollama, 200, ok).unwrap(), "press win");
        let thought = r#"{"choices":[{"message":{"content":"<think>hm</think>\npress win"}}]}"#;
        assert_eq!(reply_of(Wire::Nim, 200, thought).unwrap(), "press win");
        let bad = r#"{"error":"model 'x' not found"}"#;
        assert_eq!(reply_of(Wire::Ollama, 404, bad).unwrap_err(), "The AI service said 404: model 'x' not found");
    }

    #[test]
    fn only_a_server_on_this_pc_or_a_tool_may_go_without_a_model() {
        assert!(ready("cli:claude", ""));
        assert!(ready("http://localhost:11434/v1", ""));
        assert!(!ready("https://integrate.api.nvidia.com/v1", ""));
        assert!(ready("https://integrate.api.nvidia.com/v1", "qwen/qwen4-35b-a3b"));
        assert!(!ready("", "m"));
    }

    #[test]
    fn pictures_are_encoded_as_base64() {
        for (plain, coded) in [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("foobar", "Zm9vYmFy")] {
            assert_eq!(base64(plain.as_bytes()), coded);
        }
    }

    #[test]
    fn both_wire_formats_send_one_picture_and_read_the_words() {
        let past = [("Task: open notes".to_string(), "press win".to_string())];
        let claude = body(Wire::Claude, "m", "rules", "open notes", &past, "Ran `press win`", "AAAA");
        assert_eq!(claude["system"], "rules");
        assert_eq!(claude["messages"].as_array().unwrap().len(), 3);
        assert_eq!(claude["messages"][2]["content"][0]["source"]["data"], "AAAA");
        assert!(claude.get("temperature").is_none());
        let other = body(Wire::Chat, "m", "rules", "open notes", &[], "Task: open notes", "AAAA");
        assert_eq!(other["messages"][0]["role"], "system");
        assert_eq!(other["messages"][1]["content"][0]["image_url"]["url"], "data:image/jpeg;base64,AAAA");

        let ok = r#"{"content":[{"type":"thinking","thinking":""},{"type":"text","text":"press win"}]}"#;
        assert_eq!(reply_of(Wire::Claude, 200, ok).unwrap(), "press win");
        let ok = r#"{"choices":[{"message":{"content":"done \"ok\""}}]}"#;
        assert_eq!(reply_of(Wire::Chat, 200, ok).unwrap(), "done \"ok\"");
        let bad = r#"{"error":{"message":"invalid x-api-key"}}"#;
        assert_eq!(reply_of(Wire::Claude, 401, bad).unwrap_err(), "The AI service said 401: invalid x-api-key");
    }
}
