//! Read-only MCP over stdio (issue 2060). Discovery never starts the app or reads a window.
mod local;
mod tools;

use std::io::{self, BufRead, Read, Write};
use serde_json::{Value, json};

const CURRENT: &str = "2026-07-28";
const LEGACY: &str = "2025-11-25";
const VERSION_KEY: &str = "io.modelcontextprotocol/protocolVersion";
const MAX_LINE: u64 = 1024 * 1024;

fn info() -> Value {
    json!({"name":"rustyfiles-mcp", "version":env!("CARGO_PKG_VERSION")})
}

fn error(id: &Value, code: i32, message: &str) -> Value {
    json!({"jsonrpc":"2.0", "id":id, "error":{"code":code,"message":message}})
}

#[derive(Default)]
struct Session {
    initialized: bool,
}

impl Session {
    fn reply(&mut self, request: Value, ask: impl FnOnce(&str) -> Result<Value, &'static str>) -> Option<Value> {
        let invalid = || Some(error(&Value::Null, -32600, "Invalid Request"));
        let Some(method) = request["method"].as_str() else { return invalid() };
        if request["jsonrpc"] != "2.0" {
            return invalid();
        }
        // Notifications, including notifications/initialized, never get a reply or call the app.
        let id = request.get("id")?;
        if !(id.is_string() || id.is_i64() || id.is_u64()) {
            return invalid();
        }
        let params = &request["params"];
        if request.get("params").is_some() && !params.is_object() {
            return Some(error(id, -32602, "Expected an object for params"));
        }
        let meta = &params["_meta"];
        let modern = meta.get(VERSION_KEY).is_some() || method == "server/discover";
        if modern {
            let Some(version) = meta[VERSION_KEY].as_str() else {
                return Some(error(id, -32602, "Missing protocol version"));
            };
            if version != CURRENT {
                let mut e = error(id, -32022, "Unsupported protocol version");
                e["error"]["data"] = json!({"requested":version, "supported":[CURRENT]});
                return Some(e);
            }
            if !meta["io.modelcontextprotocol/clientCapabilities"].is_object() {
                return Some(error(id, -32602, "Missing client capabilities"));
            }
        }
        let mut result = match method {
            "server/discover" => json!({"supportedVersions":[CURRENT], "capabilities":{"tools":{}}, "ttlMs":0, "cacheScope":"private"}),
            "initialize" if !modern => {
                let Some(version) = params["protocolVersion"].as_str() else {
                    return Some(error(id, -32602, "Missing protocolVersion"));
                };
                self.initialized = true;
                let version = match version {
                    "2025-03-26" | "2025-06-18" | "2024-11-05" => version,
                    _ => LEGACY,
                };
                json!({"protocolVersion":version, "capabilities":{"tools":{}}, "serverInfo":info()})
            }
            "ping" => json!({}),
            "tools/list" | "tools/call" if !modern && !self.initialized => {
                return Some(error(id, -32602, "Initialize first or provide request metadata"));
            }
            "tools/list" if modern => json!({"tools":tools::list(), "ttlMs":0, "cacheScope":"private"}),
            "tools/list" => json!({"tools":tools::list()}),
            "tools/call" => match tools::call(params, ask) {
                Ok(data) => json!({"content":[{"type":"text","text":data.to_string()}], "structuredContent":data, "isError":false}),
                Err(tools::Error::Request(message)) => return Some(error(id, -32602, message)),
                Err(tools::Error::Tool(message)) => json!({"content":[{"type":"text","text":message}], "isError":true}),
            },
            _ => return Some(error(id, -32601, "Method not found")),
        };
        if modern {
            result["resultType"] = json!("complete");
            result["_meta"] = json!({"io.modelcontextprotocol/serverInfo":info()});
        }
        Some(json!({"jsonrpc":"2.0","id":id,"result":result}))
    }
}

fn serve(mut input: impl BufRead, mut output: impl Write) -> io::Result<()> {
    let mut session = Session::default();
    let mut line = Vec::new();
    loop {
        line.clear();
        if input.by_ref().take(MAX_LINE + 1).read_until(b'\n', &mut line)? == 0 {
            return Ok(());
        }
        let reply = if line.len() as u64 > MAX_LINE {
            if !line.ends_with(b"\n") {
                input.skip_until(b'\n')?;
            }
            error(&Value::Null, -32600, "Request too large")
        } else if let Ok(request) = serde_json::from_slice(&line) {
            let Some(reply) = session.reply(request, local::ask) else { continue };
            reply
        } else {
            error(&Value::Null, -32700, "Parse error")
        };
        writeln!(output, "{reply}")?;
        output.flush()?;
    }
}

fn main() -> io::Result<()> {
    serve(io::stdin().lock(), io::stdout().lock())
}

#[cfg(test)]
mod tests;
