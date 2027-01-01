//! AI Chat with the person's own OpenAI-compatible API key.
//! Requests go through curl in a background thread.

use serde::{Deserialize, Serialize};
use std::io::Write;
use std::process::Stdio;

pub const FILE: &str = "ai_chat.json";

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Message {
    pub role: String, // "user" | "assistant"
    pub content: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Chat {
    pub messages: Vec<Message>,
}

pub fn load() -> Chat {
    crate::store::load(FILE)
}

pub fn save(chat: &Chat) {
    crate::store::save(FILE, chat);
}

/// Check the service address before a key is sent to it: HTTPS, or plain HTTP to this
/// computer only (for local servers such as Ollama).
fn safe_base_url(url: &str) -> Result<&str, String> {
    let url = url.trim().trim_end_matches('/');
    if url.chars().any(|c| c.is_control() || c.is_whitespace() || matches!(c, '"' | '\\')) {
        return Err("The service address has characters that are not allowed.".into());
    }
    let lower = url.to_ascii_lowercase();
    if lower.strip_prefix("https://").is_some_and(|r| !r.is_empty()) {
        return Ok(url);
    }
    if let Some(rest) = lower.strip_prefix("http://") {
        let host = rest.split(['/', '?', '#']).next().unwrap_or("");
        let is_local = ["localhost", "127.0.0.1", "[::1]"].iter().any(|h| host.strip_prefix(h).is_some_and(|port| port.is_empty() || port.strip_prefix(':').is_some_and(|p| p.chars().all(|c| c.is_ascii_digit()))));
        if is_local {
            return Ok(url);
        }
        return Err("Use an https:// address. Plain http:// would send your API key unprotected.".into());
    }
    Err("The service address must start with https://.".into())
}

/// The question on its way to curl. The file goes when this value does, whatever happened.
struct RequestFile(std::path::PathBuf);

impl RequestFile {
    fn write(body: &str) -> Result<RequestFile, String> {
        let file = RequestFile(crate::store::cache_dir().join("ai_request.json"));
        crate::store::write_private(&file.0, body.as_bytes()).map_err(|e| e.to_string())?;
        Ok(file)
    }
}

impl Drop for RequestFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// What curl reads on its standard input, so the key never shows in the process list. The
/// "no-" lines win over the person's own .curlrc: it must not turn off the check of who
/// answers, or print the key.
fn curl_config(url: &str, key: &str) -> String {
    format!(
        "url = \"{url}\"\nproto = \"=http,https\"\nno-insecure\nno-verbose\nno-location\nheader = \"Authorization: Bearer {key}\"\nheader = \"Content-Type: application/json\"\nrequest = \"POST\"\nsilent\nshow-error\nmax-time = 120\n"
    )
}

/// Forget the whole conversation.
pub fn forget() {
    save(&Chat::default());
    crate::store::remove_copies(FILE);
}

/// Send the conversation and return the assistant's reply.
pub fn ask(settings: &crate::settings::AiSettings, messages: &[Message]) -> Result<String, String> {
    let key = crate::secrets::api_key(settings)?;
    let base = safe_base_url(&settings.base_url)?;
    if crate::platform::which("curl").is_none() {
        return Err("AI Chat needs curl. Install it with your package manager.".into());
    }
    let mut msgs = vec![serde_json::json!({"role": "system", "content": "You are a concise, helpful assistant inside ForgeBar, a desktop launcher."})];
    for m in messages {
        msgs.push(serde_json::json!({"role": m.role, "content": m.content}));
    }
    let body = serde_json::json!({ "model": settings.model, "messages": msgs });
    let url = format!("{}/chat/completions", base);
    let config = curl_config(&url, &key);
    let request = RequestFile::write(&body.to_string())?;
    let mut child = crate::platform::quiet_command("curl")
        .args(["--config", "-", "--data-binary"])
        .arg(format!("@{}", request.0.to_string_lossy()))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(config.as_bytes());
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    drop(request);
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    let v: serde_json::Value = serde_json::from_str(&text).map_err(|_| {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        if err.is_empty() {
            "The AI service sent an unexpected answer.".to_string()
        } else {
            err
        }
    })?;
    if let Some(msg) = v.pointer("/error/message").and_then(|m| m.as_str()) {
        return Err(msg.to_string());
    }
    v.pointer("/choices/0/message/content")
        .and_then(|c| c.as_str())
        .map(|s| s.trim().to_string())
        .ok_or_else(|| "The AI service sent no answer.".to_string())
}

#[cfg(test)]
mod tests {
    use super::{curl_config, safe_base_url};

    /// Asks curl itself: a bad option would make it stop with code 2 before it connects.
    #[test]
    fn curl_accepts_the_request() {
        use std::io::Write;
        let mut curl = crate::platform::quiet_command("curl").args(["--config", "-"]).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().unwrap();
        // Port 9 of this computer: nobody answers.
        curl.stdin.take().unwrap().write_all(curl_config("http://127.0.0.1:9/v1", "sk-test").as_bytes()).unwrap();
        assert_eq!(curl.wait().unwrap().code(), Some(7), "could not connect");
    }

    #[test]
    fn keys_only_go_to_https_or_this_computer() {
        for ok in ["https://api.openai.com/v1/", "http://localhost:11434/v1", "http://127.0.0.1", "http://[::1]:8080/v1"] {
            assert!(safe_base_url(ok).is_ok(), "{ok}");
        }
        for bad in ["http://example.com/v1", "http://localhost.evil.com", "http://localhost:80@evil.com", "ftp://x", "", "https://", "https://a\"\nheader = \"x", "https://a\\b"] {
            assert!(safe_base_url(bad).is_err(), "{bad}");
        }
    }
}
