//! Authenticated local Streamable HTTP transport for the MCP core.
//! One JSON-RPC message per HTTP request; no arbitrary file or shell access.

use crate::mcp::{McpSceneSnapshot, McpServerCore, ModelingCommandQueue, PROTOCOL_VERSION};
use getrandom::getrandom;
use serde_json::Value;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::sync::mpsc::{self, Sender, TryRecvError};
use std::sync::{Arc, atomic::{AtomicBool, Ordering}};
use std::thread::{self, JoinHandle};
use std::time::Duration;

const MAX_HEADER_BYTES: usize = 16 * 1024;
const MAX_BODY_BYTES: usize = 256 * 1024;
const PORT: u16 = 8765;

pub struct McpLanServer {
    pub endpoint: String,
    pub pairing_token: String,
    shutdown: Option<Sender<()>>,
    worker: Option<JoinHandle<()>>,
    allow_edits: Arc<AtomicBool>,
}

impl McpLanServer {
    pub fn start(queue: ModelingCommandQueue, scene: McpSceneSnapshot, allow_edits: bool) -> Result<Self, String> {
        let token = new_pairing_token()?;
        let ip = local_ipv4().ok_or_else(|| "No active local network address found. Connect to Wi-Fi and try again.".to_string())?;
        let listener = TcpListener::bind(SocketAddr::new(IpAddr::V4(ip), PORT))
            .map_err(|error| format!("Could not start local MCP server on {}:{}: {}", ip, PORT, error))?;
        listener.set_nonblocking(true).map_err(|error| error.to_string())?;
        let endpoint = format!("http://{}:{}/mcp", ip, PORT);
        let (shutdown_tx, shutdown_rx) = mpsc::channel();
        let access = Arc::new(AtomicBool::new(allow_edits));
        let core = McpServerCore::with_access(queue, scene, access.clone());
        let worker_token = token.clone();
        let worker = thread::Builder::new().name("maverick-mcp-lan".into()).spawn(move || {
            server_loop(listener, core, worker_token, shutdown_rx);
        }).map_err(|error| format!("Could not start MCP worker: {}", error))?;

        Ok(Self {
            endpoint,
            pairing_token: token,
            shutdown: Some(shutdown_tx),
            worker: Some(worker),
            allow_edits: access,
        })
    }

    pub fn set_allow_edits(&self, allow: bool) { self.allow_edits.store(allow, Ordering::Release); }

    pub fn stop(&mut self) {
        if let Some(sender) = self.shutdown.take() { let _ = sender.send(()); }
        if let Some(worker) = self.worker.take() { let _ = worker.join(); }
    }
}

impl Drop for McpLanServer {
    fn drop(&mut self) { self.stop(); }
}

fn new_pairing_token() -> Result<String, String> {
    let mut bytes = [0u8; 24];
    getrandom(&mut bytes).map_err(|error| format!("Secure random generator unavailable: {}", error))?;
    Ok(bytes.iter().map(|byte| format!("{:02x}", byte)).collect())
}

fn local_ipv4() -> Option<Ipv4Addr> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("192.0.2.1:80").ok()?;
    match socket.local_addr().ok()?.ip() {
        IpAddr::V4(address) if !address.is_unspecified() => Some(address),
        _ => None,
    }
}

fn server_loop(listener: TcpListener, core: McpServerCore, token: String, shutdown: mpsc::Receiver<()>) {
    loop {
        match shutdown.try_recv() {
            Ok(()) | Err(TryRecvError::Disconnected) => break,
            Err(TryRecvError::Empty) => {}
        }
        match listener.accept() {
            Ok((mut stream, _peer)) => {
                let _ = stream.set_read_timeout(Some(Duration::from_millis(900)));
                let _ = stream.set_write_timeout(Some(Duration::from_secs(4)));
                let _ = handle_http(&mut stream, &core, &token);
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(40));
            }
            Err(_) => thread::sleep(Duration::from_millis(100)),
        }
    }
}

fn handle_http(stream: &mut TcpStream, core: &McpServerCore, token: &str) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut request_line = String::new();
    if reader.read_line(&mut request_line)? == 0 { return Ok(()); }
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let path = parts.next().unwrap_or("");
    let mut headers = std::collections::HashMap::<String, String>::new();
    let mut header_bytes = request_line.len();
    loop {
        let mut line = String::new();
        let read = reader.read_line(&mut line)?;
        if read == 0 { return respond(stream, 400, "Bad Request", None); }
        header_bytes += read;
        if header_bytes > MAX_HEADER_BYTES { return respond(stream, 431, "Request Header Fields Too Large", None); }
        if line == "\r\n" || line == "\n" { break; }
        if let Some((name, value)) = line.split_once(':') {
            headers.insert(name.trim().to_ascii_lowercase(), value.trim().to_string());
        } else {
            return respond(stream, 400, "Bad Request", None);
        }
    }

    if path != "/mcp" { return respond(stream, 404, "Not Found", None); }
    if let Some(origin) = headers.get("origin") {
        if !valid_origin(origin) { return respond(stream, 403, "Forbidden", None); }
    }
    let expected = format!("Bearer {}", token);
    let supplied = headers.get("authorization").map(String::as_str).unwrap_or("");
    if !constant_time_eq(supplied.as_bytes(), expected.as_bytes()) {
        return respond(stream, 401, "Unauthorized", None);
    }
    if method == "GET" || method == "DELETE" {
        return respond(stream, 405, "Method Not Allowed", None);
    }
    if method != "POST" { return respond(stream, 405, "Method Not Allowed", None); }
    if !headers.get("content-type").map_or(false, |v| v.to_ascii_lowercase().starts_with("application/json")) {
        return respond(stream, 415, "Unsupported Media Type", None);
    }
    let accept = headers.get("accept").map(|value| value.to_ascii_lowercase()).unwrap_or_default();
    if !accept.contains("application/json") || !accept.contains("text/event-stream") {
        return respond(stream, 406, "Not Acceptable", None);
    }
    if headers.contains_key("transfer-encoding") {
        return respond(stream, 400, "Chunked transfer encoding is not supported", None);
    }
    let length = match headers.get("content-length").and_then(|v| v.parse::<usize>().ok()) {
        Some(value) if value <= MAX_BODY_BYTES => value,
        Some(_) => return respond(stream, 413, "Payload Too Large", None),
        None => return respond(stream, 411, "Length Required", None),
    };
    let mut body = vec![0u8; length];
    reader.read_exact(&mut body)?;
    let message: Value = match serde_json::from_slice(&body) {
        Ok(value) => value,
        Err(_) => return respond(stream, 400, "Invalid JSON", None),
    };

    let method_name = message.get("method").and_then(Value::as_str).unwrap_or("");
    if method_name == "initialize" {
        if headers.get("mcp-protocol-version").map_or(false, |version| version != PROTOCOL_VERSION) {
            return respond(stream, 400, "Unsupported MCP-Protocol-Version", None);
        }
    } else if headers.get("mcp-protocol-version").map(String::as_str) != Some(PROTOCOL_VERSION) {
        return respond(stream, 400, "Missing or unsupported MCP-Protocol-Version", None);
    }
    let response = core.handle_message(&message);
    match response {
        Some(value) => {
            let bytes = serde_json::to_vec(&value).unwrap_or_else(|_| b"{}".to_vec());
            respond_bytes(stream, 200, "OK", Some(("application/json", bytes)))
        }
        None => respond(stream, 202, "Accepted", None),
    }
}

fn valid_origin(origin: &str) -> bool {
    let authority = match origin.strip_prefix("http://").or_else(|| origin.strip_prefix("https://")) {
        Some(value) => value,
        None => return false,
    };
    if authority.is_empty() || authority.contains('/') || authority.contains('@') { return false; }
    let host = if authority.starts_with('[') {
        match authority.find(']') {
            Some(end) => {
                let suffix = &authority[end + 1..];
                if !suffix.is_empty() && (!suffix.starts_with(':') || !suffix[1..].chars().all(|c| c.is_ascii_digit())) {
                    return false;
                }
                &authority[..=end]
            }
            None => return false,
        }
    } else {
        let mut parts = authority.splitn(2, ':');
        let host = parts.next().unwrap_or("");
        if let Some(port) = parts.next() {
            if port.is_empty() || !port.chars().all(|character| character.is_ascii_digit()) { return false; }
        }
        host
    };
    matches!(host, "localhost" | "127.0.0.1" | "[::1]")
}

fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    let mut difference = left.len() ^ right.len();
    let max = left.len().max(right.len());
    for index in 0..max {
        difference |= (left.get(index).copied().unwrap_or(0) ^ right.get(index).copied().unwrap_or(0)) as usize;
    }
    difference == 0
}

fn respond(stream: &mut TcpStream, status: u16, reason: &str, body: Option<&str>) -> std::io::Result<()> {
    let payload = body.map(|text| ("text/plain; charset=utf-8", text.as_bytes().to_vec()));
    respond_bytes(stream, status, reason, payload)
}

fn respond_bytes(stream: &mut TcpStream, status: u16, reason: &str, body: Option<(&str, Vec<u8>)>) -> std::io::Result<()> {
    let (content_type, bytes) = body.unwrap_or(("application/json", Vec::new()));
    write!(stream, "HTTP/1.1 {} {}\r\n", status, reason)?;
    write!(stream, "Content-Type: {}\r\n", content_type)?;
    write!(stream, "Content-Length: {}\r\n", bytes.len())?;
    write!(stream, "Connection: close\r\n")?;
    write!(stream, "Cache-Control: no-store\r\n\r\n")?;
    stream.write_all(&bytes)?;
    stream.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn http_transport_requires_bearer_pairing_token() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let core = McpServerCore::new(ModelingCommandQueue::default());
        let worker = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            handle_http(&mut stream, &core, "test-token").unwrap();
        });
        let mut client = TcpStream::connect(address).unwrap();
        client.write_all(b"POST /mcp HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nAccept: application/json, text/event-stream\r\nContent-Length: 40\r\n\r\n{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ping\"}").unwrap();
        client.shutdown(std::net::Shutdown::Write).unwrap();
        let mut response = String::new();
        client.read_to_string(&mut response).unwrap();
        worker.join().unwrap();
        assert!(response.starts_with("HTTP/1.1 401 Unauthorized"));
    }

    #[test]
    fn http_transport_serves_authenticated_initialize() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let core = McpServerCore::new(ModelingCommandQueue::default());
        let worker = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            handle_http(&mut stream, &core, "test-token").unwrap();
        });
        let body = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#;
        let request = format!(
            "POST /mcp HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer test-token\r\nContent-Type: application/json\r\nAccept: application/json, text/event-stream\r\nContent-Length: {}\r\n\r\n{}",
            body.len(), body
        );
        let mut client = TcpStream::connect(address).unwrap();
        client.write_all(request.as_bytes()).unwrap();
        client.shutdown(std::net::Shutdown::Write).unwrap();
        let mut response = String::new();
        client.read_to_string(&mut response).unwrap();
        worker.join().unwrap();
        assert!(response.starts_with("HTTP/1.1 200 OK"));
        assert!(response.contains(PROTOCOL_VERSION));
    }

    #[test]
    fn origin_validation_rejects_remote_web_origins() {
        assert!(valid_origin("http://localhost"));
        assert!(valid_origin("http://127.0.0.1"));
        assert!(valid_origin("http://localhost:3000"));
        assert!(valid_origin("https://[::1]:5173"));
        assert!(!valid_origin("https://evil.example"));
        assert!(!valid_origin("http://192.168.1.20"));
        assert!(!valid_origin("http://localhost.evil.example"));
        assert!(!valid_origin("http://localhost@evil.example"));
    }

    #[test]
    fn token_comparison_checks_equal_and_unequal_values() {
        assert!(constant_time_eq(b"secret", b"secret"));
        assert!(!constant_time_eq(b"secret", b"secreT"));
        assert!(!constant_time_eq(b"secret", b"short"));
    }

    #[test]
    fn generated_pairing_token_is_192_bits_of_hex() {
        let token = new_pairing_token().unwrap();
        assert_eq!(token.len(), 48);
        assert!(token.chars().all(|character| character.is_ascii_hexdigit()));
    }
}
