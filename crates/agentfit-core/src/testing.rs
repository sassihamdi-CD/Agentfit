//! Test utilities: a tiny mock Ollama HTTP server backed by the workspace
//! `fixtures/ollama` JSON files.
//!
//! Not intended for production use. It binds to 127.0.0.1 on an ephemeral
//! port and serves the same `/api/*` surface the real client uses, enabling
//! deterministic mock-HTTP tests without downloading models.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

/// How the mock answers `POST /api/chat`.
#[derive(Debug, Clone)]
pub enum ChatBehavior {
    /// Serve chat-tool-call.json (native tool_calls).
    ToolCall,
    /// Serve chat-no-tool.json (prose, no call).
    NoTool,
    /// Serve chat-wrong-name.json.
    WrongName,
    /// Return arguments that are not valid JSON objects.
    MalformedArguments,
    /// Serve chat-content-tool-call.json (call embedded in content).
    ContentToolCall,
    /// Serve chat-declined.json (explicit prose decline).
    Declined,
    /// Serve chat-empty.json.
    Empty,
    /// Serve chat-length.json (done_reason=length).
    Length,
    /// Delay the response (timeout tests).
    Delay(Duration),
    /// Return an Ollama-style error with HTTP 500.
    ApiError,
}

/// A recorded HTTP request.
#[derive(Debug, Clone)]
pub struct RecordedRequest {
    pub method: String,
    pub path: String,
    pub body: String,
}

/// Running mock server handle.
pub struct MockOllamaServer {
    addr: std::net::SocketAddr,
    requests: Arc<Mutex<Vec<RecordedRequest>>>,
}

impl MockOllamaServer {
    /// Start serving fixtures from `fixtures_dir`.
    pub async fn start(fixtures_dir: PathBuf, chat: ChatBehavior) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind mock ollama");
        let addr = listener.local_addr().expect("mock addr");
        let requests = Arc::new(Mutex::new(Vec::new()));
        let req_log = requests.clone();

        tokio::spawn(async move {
            loop {
                let (stream, _) = match listener.accept().await {
                    Ok(pair) => pair,
                    Err(_) => break,
                };
                let fixtures = fixtures_dir.clone();
                let behavior = chat.clone();
                let log = req_log.clone();
                tokio::spawn(async move {
                    let _ = handle_connection(stream, fixtures, behavior, log).await;
                });
            }
        });

        Self { addr, requests }
    }

    /// Base URL the client should use.
    pub fn url(&self) -> String {
        format!("http://{}", self.addr)
    }

    /// All requests received so far.
    pub fn requests(&self) -> Vec<RecordedRequest> {
        self.requests.lock().expect("request lock").clone()
    }

    /// Number of requests to a path containing `needle`.
    pub fn count_path(&self, needle: &str) -> usize {
        self.requests
            .lock()
            .expect("lock")
            .iter()
            .filter(|r| r.path.contains(needle))
            .count()
    }
}

async fn read_request(stream: &mut TcpStream) -> Option<(String, String, String)> {
    let mut buffer = Vec::with_capacity(4096);
    let mut chunk = [0u8; 2048];
    let header_end;
    loop {
        let n = stream.read(&mut chunk).await.ok()?;
        if n == 0 {
            return None;
        }
        buffer.extend_from_slice(&chunk[..n]);
        if let Some(pos) = find_subslice(&buffer, b"\r\n\r\n") {
            header_end = pos + 4;
            break;
        }
    }

    let header_text = String::from_utf8_lossy(&buffer[..header_end]).to_string();
    let mut lines = header_text.lines();
    let request_line = lines.next().unwrap_or("");
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("GET").to_string();
    let path = parts.next().unwrap_or("/").to_string();

    let mut content_length = 0usize;
    for line in lines {
        if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
            content_length = value.trim().parse().unwrap_or(0);
        }
    }

    let mut body = buffer[header_end..].to_vec();
    while body.len() < content_length {
        let n = stream.read(&mut chunk).await.ok()?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&chunk[..n]);
    }
    body.truncate(content_length);
    let body = String::from_utf8_lossy(&body).to_string();
    Some((method, path, body))
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

async fn write_response(stream: &mut TcpStream, status: &str, content_type: &str, body: &[u8]) {
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(head.as_bytes()).await;
    let _ = stream.write_all(body).await;
    let _ = stream.flush().await;
}

fn fixture_json(dir: &std::path::Path, name: &str) -> Vec<u8> {
    std::fs::read(dir.join(name)).unwrap_or_else(|e| panic!("missing fixture {name}: {e}"))
}

async fn handle_connection(
    mut stream: TcpStream,
    fixtures: PathBuf,
    behavior: ChatBehavior,
    log: Arc<Mutex<Vec<RecordedRequest>>>,
) -> std::io::Result<()> {
    let Some((method, path, body)) = read_request(&mut stream).await else {
        return Ok(());
    };
    log.lock().expect("lock").push(RecordedRequest {
        method: method.clone(),
        path: path.clone(),
        body: body.clone(),
    });

    let path_only = path.split('?').next().unwrap_or(&path);

    // GET endpoints.
    if method == "GET" {
        let file = match path_only {
            "/api/version" => Some("version.json"),
            "/api/tags" => Some("tags.json"),
            "/api/ps" => Some("ps.json"),
            _ => None,
        };
        if let Some(file) = file {
            let bytes = fixture_json(&fixtures, file);
            write_response(&mut stream, "200 OK", "application/json", &bytes).await;
            return Ok(());
        }
    }

    if method == "POST" && path_only == "/api/show" {
        let model = serde_json::from_str::<serde_json::Value>(&body)
            .ok()
            .and_then(|v| v.get("model").and_then(|m| m.as_str()).map(str::to_string))
            .unwrap_or_default();
        let file = if model.contains("demo-coder") {
            Some("show-demo-coder.json")
        } else if model.contains("demo-small") {
            Some("show-demo-small.json")
        } else {
            None
        };
        if let Some(file) = file {
            let bytes = fixture_json(&fixtures, file);
            write_response(&mut stream, "200 OK", "application/json", &bytes).await;
        } else {
            let err = format!(r#"{{"error":"model '{model}' not found (mock)"}}"#);
            write_response(
                &mut stream,
                "404 Not Found",
                "application/json",
                err.as_bytes(),
            )
            .await;
        }
        return Ok(());
    }

    if method == "POST" && path_only == "/api/chat" {
        match behavior {
            ChatBehavior::Delay(d) => {
                tokio::time::sleep(d).await;
                let bytes = fixture_json(&fixtures, "chat-tool-call.json");
                write_response(&mut stream, "200 OK", "application/json", &bytes).await;
            }
            ChatBehavior::ApiError => {
                let err = r#"{"error":"mock model does not support tools"}"#;
                write_response(
                    &mut stream,
                    "500 Internal Server Error",
                    "application/json",
                    err.as_bytes(),
                )
                .await;
            }
            ChatBehavior::MalformedArguments => {
                let body = serde_json::json!({
                    "model": "demo-coder:7b",
                    "message": {
                        "role": "assistant",
                        "content": "",
                        "tool_calls": [{
                            "function": {
                                "name": "agentfit_ping",
                                "arguments": "{not valid json"
                            }
                        }]
                    },
                    "done": true
                });
                write_response(
                    &mut stream,
                    "200 OK",
                    "application/json",
                    serde_json::to_vec(&body).unwrap().as_slice(),
                )
                .await;
            }
            other => {
                let file = match other {
                    ChatBehavior::NoTool => "chat-no-tool.json",
                    ChatBehavior::Declined => "chat-declined.json",
                    ChatBehavior::Empty => "chat-empty.json",
                    ChatBehavior::Length => "chat-length.json",
                    ChatBehavior::WrongName => "chat-wrong-name.json",
                    ChatBehavior::ContentToolCall => "chat-content-tool-call.json",
                    _ => "chat-tool-call.json",
                };
                let bytes = fixture_json(&fixtures, file);
                write_response(&mut stream, "200 OK", "application/json", &bytes).await;
            }
        }
        return Ok(());
    }

    let err = r#"{"error":"not found (mock)"}"#;
    write_response(
        &mut stream,
        "404 Not Found",
        "application/json",
        err.as_bytes(),
    )
    .await;
    Ok(())
}

/// Helper: map of fixture show files by model substring (used by tests that
/// build reports without the server).
pub fn show_fixture_map() -> HashMap<&'static str, &'static str> {
    HashMap::from([
        ("demo-coder", "show-demo-coder.json"),
        ("demo-small", "show-demo-small.json"),
    ])
}
