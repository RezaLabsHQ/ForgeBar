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
    // The key is passed on stdin (config) so it never shows in the process list.
    let config = format!(
        "url = \"{}\"\nproto = \"=http,https\"\nheader = \"Authorization: Bearer {}\"\nheader = \"Content-Type: application/json\"\nrequest = \"POST\"\nsilent\nshow-error\nmax-time = 120\n",
        url,
        key
    );
    let body_path = crate::store::cache_dir().join("ai_request.json");
    crate::store::write_private(&body_path, body.to_string().as_bytes()).map_err(|e| e.to_string())?;
    let mut child = crate::platform::quiet_command("curl")
        .args(["--config", "-", "--data-binary"])
        .arg(format!("@{}", body_path.to_string_lossy()))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(config.as_bytes());
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&body_path);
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
    use super::safe_base_url;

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
