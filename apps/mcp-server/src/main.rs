//! salver-mcp: an MCP server (stdio, JSON-RPC) that lets any MCP-capable AI
//! (Claude, Cursor, ...) control an Android phone through Salver.
//!
//! The phone is reached over ADB (USB or Wi-Fi debugging). Every tool call
//! is turned into an agent-core `Action`, validated, and run through the
//! same safety classification as the on-device agent: Approve-level actions
//! (call, SMS, install, uninstall, delete) refuse to run unless the caller
//! passes `confirm: true` — which the AI must only do after the user has
//! explicitly approved in the host app.
//!
//! Extra tool: `salver_run_goal` plans with an LLM (SALVER_LLM_API_KEY) and
//! executes the whole task through the full Agent loop with DenySensitive,
//! so an LLM-planned call/SMS/etc. stops and reports NeedUser instead of
//! running — by design.
mod adb;

use adb::{AdbDevice, AdbRunner, RealAdb};
use agent_android_bridge::{action_to_json, escape_json, parse_json, Json};
use agent_core::*;
use std::io::{BufRead, Write};

fn main() {
    let argv: Vec<String> = std::env::args().collect();
    let serial = std::env::var("SALVER_ADB_SERIAL")
        .ok()
        .filter(|s| !s.is_empty());
    let mut server = Server {
        device: AdbDevice {
            runner: RealAdb { serial },
        },
        // CLI --yes is the person at the keyboard. MCP and HTTP do not trust
        // a confirm flag from the model on its own.
        trust_confirm_flag: false,
        confirm_sensitive: tty_confirm_action,
        http_token: String::new(),
    };
    match argv.get(1).map(|s| s.as_str()) {
        // HTTP mode: REST + OpenAI/Anthropic tool definitions + OpenAPI spec,
        // for ChatGPT Actions, web agents, and anything that speaks HTTP.
        Some("--http") => {
            let port: u16 = argv
                .get(2)
                .and_then(|p| p.parse().ok())
                .or_else(|| {
                    std::env::var("SALVER_HTTP_PORT")
                        .ok()
                        .and_then(|p| p.parse().ok())
                })
                .unwrap_or(8930);
            match resolve_http_token() {
                Ok(token) => {
                    server.http_token = token.clone();
                    eprintln!("Authorization: Bearer {token}");
                    server.serve_http(port);
                }
                Err(e) => {
                    eprintln!("error: {e}");
                    std::process::exit(1);
                }
            }
        }
        Some("--help") | Some("-h") => print_usage(),
        // One-shot CLI mode: `salver-mcp tap 100 200`, `salver-mcp perceive`, ...
        Some(tool) if !tool.starts_with('-') => {
            server.trust_confirm_flag = true;
            let code = server.cli_tool(tool, &argv[2..]);
            std::process::exit(code);
        }
        // Default: MCP over stdio (Claude Desktop/Code, Cursor, ...).
        _ => server.serve_stdio(),
    }
}

fn print_usage() {
    println!("salver-mcp — control an Android phone through the Salver safety gate\n\
\n\
USAGE:\n\
  salver-mcp                     MCP server over stdio (for AI desktop apps)\n\
  salver-mcp --http [port]       HTTP API on 127.0.0.1 (default port 8930).\n\
                                 Prints a bearer token; every request must send\n\
                                 Authorization: Bearer <token>. Set SALVER_HTTP_TOKEN to choose it.\n\
  salver-mcp <tool> [args]       one-shot CLI: perceive | tap X Y | tap-text TEXT | swipe X1 Y1 X2 Y2 [MS]\n\
                                 | type TEXT | key NAME | launch PACKAGE | open-url URL | screenshot\n\
                                 | call NUMBER --yes | sms NUMBER BODY --yes | setting KEY VALUE\n\
                                 | install PATH --yes | uninstall PACKAGE --yes | delete PATH --yes\n\
                                 | run-goal \"goal text\"\n\
  Sensitive tools need a person. CLI: pass --yes. MCP and HTTP: confirm=true only\n\
  requests a prompt on this computer; nothing runs until someone types yes.");
}

impl Server {
    fn serve_stdio(&mut self) {
        let stdin = std::io::stdin();
        let mut stdout = std::io::stdout();
        for line in stdin.lock().lines() {
            let line = match line {
                Ok(l) => l,
                Err(_) => break,
            };
            if line.trim().is_empty() {
                continue;
            }
            if let Some(reply) = self.handle(&line) {
                writeln!(stdout, "{reply}").ok();
                stdout.flush().ok();
            }
        }
    }

    fn serve_http(&mut self, port: u16) {
        let listener = std::net::TcpListener::bind(("127.0.0.1", port)).unwrap_or_else(|e| {
            eprintln!("cannot bind 127.0.0.1:{port}: {e}");
            std::process::exit(1);
        });
        eprintln!("salver-mcp HTTP API on http://127.0.0.1:{port}  (GET /health /tools /tools/openai.json /tools/anthropic.json /openapi.json, POST /call)");
        eprintln!("loopback only; browser Origin headers are rejected.");
        for stream in listener.incoming() {
            let mut stream = match stream {
                Ok(s) => s,
                Err(_) => continue,
            };
            let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(5)));
            let (status, body) = match read_http_request(&mut stream) {
                Ok((method, path, headers, req_body)) => {
                    self.dispatch_http(&method, &path, &headers, &req_body)
                }
                Err(e) => (400, format!("{{\"error\":\"{}\"}}", escape_json(&e))),
            };
            let reason = reason_phrase(status);
            let resp = format!(
                "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(resp.as_bytes());
            let _ = stream.flush();
            let _ = stream.shutdown(std::net::Shutdown::Both);
        }
    }

    fn dispatch_http(
        &mut self,
        method: &str,
        path: &str,
        headers: &str,
        body: &str,
    ) -> (u16, String) {
        if header_value(headers, "origin").is_some() {
            return (
                403,
                "{\"error\":\"browser requests are not accepted\"}".to_string(),
            );
        }
        if !host_is_loopback(header_value(headers, "host").unwrap_or("")) {
            return (403, "{\"error\":\"host is not loopback\"}".to_string());
        }
        if !authorize_header(
            header_value(headers, "authorization").unwrap_or(""),
            &self.http_token,
        ) {
            return (401, "{\"error\":\"unauthorized\"}".to_string());
        }
        self.handle_http(method, path, body)
    }

    /// Transport-independent HTTP semantics (unit-tested). Auth and the Host
    /// check live in `dispatch_http`, because unit tests call this directly.
    pub fn handle_http(&mut self, method: &str, path: &str, body: &str) -> (u16, String) {
        let path = path.split('?').next().unwrap_or(path);
        match (method, path) {
            ("GET", "/health") => (200, "{\"ok\":true,\"server\":\"salver-mcp\"}".to_string()),
            ("GET", "/tools") => (200, tools_list_json()),
            ("GET", "/tools/openai.json") => (200, openai_tools_json()),
            ("GET", "/tools/anthropic.json") => (200, anthropic_tools_json()),
            ("GET", "/openapi.json") => (200, openapi_json()),
            ("POST", "/call") => {
                let req = match parse_json(body) {
                    Ok(j) => j,
                    Err(e) => {
                        return (
                            400,
                            format!("{{\"error\":\"bad json: {}\"}}", escape_json(&e)),
                        )
                    }
                };
                let name = req.get("tool").and_then(|v| v.as_str()).unwrap_or("");
                let args = req.get("arguments").cloned().unwrap_or(Json::Null);
                match self.call_tool(name, &args) {
                    Ok(t) => (200, format!("{{\"result\":\"{}\"}}", escape_json(&t))),
                    Err(e) => (400, format!("{{\"error\":\"{}\"}}", escape_json(&e))),
                }
            }
            _ => (404, "{\"error\":\"not found\"}".to_string()),
        }
    }

    /// One-shot CLI dispatch. Returns a process exit code.
    fn cli_tool(&mut self, tool: &str, rest: &[String]) -> i32 {
        let yes = rest.iter().any(|a| a == "--yes");
        let pos: Vec<&String> = rest.iter().filter(|a| *a != "--yes").collect();
        let confirm = if yes { ",\"confirm\":true" } else { "" };
        let (name, args_json) = match (tool, pos.len()) {
            ("perceive", _) => ("salver_perceive", "{}".to_string()),
            ("tap", 2) => match (must_i32(pos[0]), must_i32(pos[1])) {
                (Ok(x), Ok(y)) => ("salver_tap", format!("{{\"x\":{x},\"y\":{y}}}")),
                (Err(e), _) | (_, Err(e)) => {
                    eprintln!("error: {e}");
                    return 1;
                }
            },
            ("tap-text", 1) => (
                "salver_tap_text",
                format!("{{\"text\":\"{}\"}}", escape_json(pos[0])),
            ),
            ("swipe", 4) => match (
                must_i32(pos[0]),
                must_i32(pos[1]),
                must_i32(pos[2]),
                must_i32(pos[3]),
            ) {
                (Ok(x1), Ok(y1), Ok(x2), Ok(y2)) => (
                    "salver_swipe",
                    format!("{{\"x1\":{x1},\"y1\":{y1},\"x2\":{x2},\"y2\":{y2}}}"),
                ),
                _ => {
                    eprintln!("error: swipe coordinates must be integers");
                    return 1;
                }
            },
            ("swipe", 5) => match (
                must_i32(pos[0]),
                must_i32(pos[1]),
                must_i32(pos[2]),
                must_i32(pos[3]),
                must_i32(pos[4]),
            ) {
                (Ok(x1), Ok(y1), Ok(x2), Ok(y2), Ok(ms)) if ms >= 0 => (
                    "salver_swipe",
                    format!("{{\"x1\":{x1},\"y1\":{y1},\"x2\":{x2},\"y2\":{y2},\"ms\":{ms}}}"),
                ),
                _ => {
                    eprintln!("error: swipe coordinates must be integers");
                    return 1;
                }
            },
            ("type", 1) => (
                "salver_type",
                format!("{{\"text\":\"{}\"}}", escape_json(pos[0])),
            ),
            ("key", 1) => (
                "salver_key",
                format!("{{\"name\":\"{}\"}}", escape_json(pos[0])),
            ),
            ("launch", 1) => (
                "salver_launch_app",
                format!("{{\"package\":\"{}\"}}", escape_json(pos[0])),
            ),
            ("open-url", 1) => (
                "salver_open_url",
                format!("{{\"url\":\"{}\"}}", escape_json(pos[0])),
            ),
            ("screenshot", _) => ("salver_screenshot", "{}".to_string()),
            ("call", 1) => (
                "salver_call",
                format!("{{\"number\":\"{}\"{confirm}}}", escape_json(pos[0])),
            ),
            ("sms", 2) => (
                "salver_send_sms",
                format!(
                    "{{\"number\":\"{}\",\"body\":\"{}\"{confirm}}}",
                    escape_json(pos[0]),
                    escape_json(pos[1])
                ),
            ),
            ("setting", 2) => (
                "salver_set_setting",
                format!(
                    "{{\"key\":\"{}\",\"value\":\"{}\"}}",
                    escape_json(pos[0]),
                    escape_json(pos[1])
                ),
            ),
            ("install", 1) => (
                "salver_install_apk",
                format!("{{\"path\":\"{}\"{confirm}}}", escape_json(pos[0])),
            ),
            ("uninstall", 1) => (
                "salver_uninstall_app",
                format!("{{\"package\":\"{}\"{confirm}}}", escape_json(pos[0])),
            ),
            ("delete", 1) => (
                "salver_delete_file",
                format!("{{\"path\":\"{}\"{confirm}}}", escape_json(pos[0])),
            ),
            ("run-goal", 1) => (
                "salver_run_goal",
                format!("{{\"goal\":\"{}\"}}", escape_json(pos[0])),
            ),
            _ => {
                print_usage();
                return 2;
            }
        };
        let args = parse_json(&args_json).unwrap_or(Json::Null);
        match self.call_tool(name, &args) {
            Ok(t) => {
                println!("{t}");
                0
            }
            Err(e) => {
                eprintln!("error: {e}");
                1
            }
        }
    }
}

/// Tool definitions in OpenAI function-calling format.
pub fn openai_tools_json() -> String {
    let mut out = String::from("[");
    for (idx, (name, desc, props)) in TOOLS.iter().enumerate() {
        if idx > 0 {
            out.push(',');
        }
        out.push_str(&format!(
            "{{\"type\":\"function\",\"function\":{{\"name\":\"{name}\",\"description\":\"{}\",\"parameters\":{{\"type\":\"object\",\"properties\":{props}}}}}}}",
            escape_json(desc)
        ));
    }
    out.push(']');
    out
}

/// Tool definitions in Anthropic tool-use format.
pub fn anthropic_tools_json() -> String {
    let mut out = String::from("[");
    for (idx, (name, desc, props)) in TOOLS.iter().enumerate() {
        if idx > 0 {
            out.push(',');
        }
        out.push_str(&format!(
            "{{\"name\":\"{name}\",\"description\":\"{}\",\"input_schema\":{{\"type\":\"object\",\"properties\":{props}}}}}",
            escape_json(desc)
        ));
    }
    out.push(']');
    out
}

/// A minimal OpenAPI 3.1 document so ChatGPT Actions / generic REST clients
/// can import Salver's single /call endpoint.
pub fn openapi_json() -> String {
    let mut names = String::new();
    for (idx, (name, desc, _)) in TOOLS.iter().enumerate() {
        if idx > 0 {
            names.push_str(", ");
        }
        names.push_str(&format!("{name} ({desc})"));
    }
    format!(
        "{{\"openapi\":\"3.1.0\",\"info\":{{\"title\":\"Salver phone control\",\"version\":\"1.0.0\",\"description\":\"Control an Android phone through the Salver safety gate. Tools: {}\"}},\"paths\":{{\"/call\":{{\"post\":{{\"operationId\":\"callTool\",\"summary\":\"Call one Salver tool\",\"requestBody\":{{\"required\":true,\"content\":{{\"application/json\":{{\"schema\":{{\"type\":\"object\",\"properties\":{{\"tool\":{{\"type\":\"string\"}},\"arguments\":{{\"type\":\"object\"}}}},\"required\":[\"tool\"]}}}}}}}},\"responses\":{{\"200\":{{\"description\":\"Tool result\"}}}}}}}}}}}}",
        escape_json(&names)
    )
}

struct Server {
    device: AdbDevice<RealAdb>,
    trust_confirm_flag: bool,
    confirm_sensitive: fn(&Action) -> bool,
    http_token: String,
}

fn text_result(text: &str, is_error: bool) -> String {
    format!(
        "{{\"content\":[{{\"type\":\"text\",\"text\":\"{}\"}}],\"isError\":{}}}",
        escape_json(text),
        is_error
    )
}

const TOOLS: &[(&str, &str, &str)] = &[
    ("salver_perceive", "See the phone's current screen: app, visible text, and tappable elements with coordinates.", "{}"),
    ("salver_tap", "Tap at coordinates.", "{\"x\":{\"type\":\"integer\"},\"y\":{\"type\":\"integer\"}}"),
    ("salver_tap_text", "Tap the element whose text/content-description contains the given text.", "{\"text\":{\"type\":\"string\"}}"),
    ("salver_swipe", "Swipe from one point to another.", "{\"x1\":{\"type\":\"integer\"},\"y1\":{\"type\":\"integer\"},\"x2\":{\"type\":\"integer\"},\"y2\":{\"type\":\"integer\"},\"ms\":{\"type\":\"integer\"}}"),
    ("salver_type", "Type text into the focused field.", "{\"text\":{\"type\":\"string\"}}"),
    ("salver_key", "Press a key: BACK, HOME, ENTER, RECENTS, POWER, VOLUME_UP, VOLUME_DOWN, MENU.", "{\"name\":{\"type\":\"string\"}}"),
    ("salver_launch_app", "Launch an app by package name.", "{\"package\":{\"type\":\"string\"}}"),
    ("salver_open_url", "Open a URL on the phone.", "{\"url\":{\"type\":\"string\"}}"),
    ("salver_call", "Call a number. SENSITIVE: confirm=true only asks; a person at this computer must approve the prompt (CLI: pass --yes).", "{\"number\":{\"type\":\"string\"},\"confirm\":{\"type\":\"boolean\"}}"),
    ("salver_send_sms", "Open the SMS composer with this number and body. Does not press Send. SENSITIVE: needs confirm=true and a person at this computer (CLI: --yes).", "{\"number\":{\"type\":\"string\"},\"body\":{\"type\":\"string\"},\"confirm\":{\"type\":\"boolean\"}}"),
    ("salver_set_setting", "Change a device setting via adb settings (system./global./secure. prefix, default system.). Notified when it runs.", "{\"key\":{\"type\":\"string\"},\"value\":{\"type\":\"string\"}}"),
    ("salver_install_apk", "Install an APK file from this computer. SENSITIVE: needs confirm=true and a person at this computer (CLI: --yes).", "{\"path\":{\"type\":\"string\"},\"confirm\":{\"type\":\"boolean\"}}"),
    ("salver_uninstall_app", "Uninstall an app. SENSITIVE: needs confirm=true and a person at this computer (CLI: --yes).", "{\"package\":{\"type\":\"string\"},\"confirm\":{\"type\":\"boolean\"}}"),
    ("salver_delete_file", "Delete a file on the phone. SENSITIVE: needs confirm=true and a person at this computer (CLI: --yes).", "{\"path\":{\"type\":\"string\"},\"confirm\":{\"type\":\"boolean\"}}"),
    ("salver_screenshot", "Take a screenshot of the phone (returns a PNG image).", "{}"),
    ("salver_run_goal", "Run a whole natural-language goal with the LLM planner (needs SALVER_LLM_API_KEY). Sensitive steps stop with NeedUser by design.", "{\"goal\":{\"type\":\"string\"}}"),
];

fn tools_list_json() -> String {
    let mut out = String::from("{\"tools\":[");
    for (i, (name, desc, props)) in TOOLS.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&format!(
            "{{\"name\":\"{name}\",\"description\":\"{}\",\"inputSchema\":{{\"type\":\"object\",\"properties\":{props}}}}}",
            escape_json(desc)
        ));
    }
    out.push_str("]}");
    out
}

impl Server {
    fn handle(&mut self, line: &str) -> Option<String> {
        let req = match parse_json(line) {
            Ok(j) => j,
            Err(e) => {
                return Some(format!(
                    "{{\"jsonrpc\":\"2.0\",\"id\":null,\"error\":{{\"code\":-32700,\"message\":\"{}\"}}}}",
                    escape_json(&e)
                ));
            }
        };
        let id = req.get("id").cloned();
        let method = req.get("method").and_then(|m| m.as_str()).unwrap_or("");
        let result: Result<String, String> = match method {
            "initialize" => Ok(format!(
                "{{\"protocolVersion\":\"2024-11-05\",\"capabilities\":{{\"tools\":{{}}}},\"serverInfo\":{{\"name\":\"salver\",\"version\":\"{}\"}}}}",
                env!("CARGO_PKG_VERSION")
            )),
            "ping" => Ok("{}".to_string()),
            "tools/list" => Ok(tools_list_json()),
            "tools/call" => {
                let params = req.get("params").cloned().unwrap_or(Json::Null);
                let name = params.get("name").and_then(|n| n.as_str()).unwrap_or("").to_string();
                let args = params.get("arguments").cloned().unwrap_or(Json::Null);
                match self.call_tool(&name, &args) {
                    Ok(t) => Ok(text_result(&t, false)),
                    Err(e) => Ok(text_result(&e, true)),
                }
            }
            _ => {
                if method.starts_with("notifications/") { return None; }
                Err(format!("method not found: {method}"))
            }
        };
        let id = id?;
        let id_json = agent_android_bridge::value_to_json(&id);
        Some(match result {
            Ok(r) => format!("{{\"jsonrpc\":\"2.0\",\"id\":{id_json},\"result\":{r}}}"),
            Err(e) => format!(
                "{{\"jsonrpc\":\"2.0\",\"id\":{id_json},\"error\":{{\"code\":-32601,\"message\":\"{}\"}}}}",
                escape_json(&e)
            ),
        })
    }

    /// The safety gate: validate, deny-list, then classify.
    /// Approve actions need confirm=true. On MCP and HTTP that flag only
    /// requests a local human prompt; it never executes by itself.
    /// CLI sets `trust_confirm_flag` because `--yes` was typed by a person.
    fn gated(&mut self, action: Action, args: &Json) -> Result<String, String> {
        action
            .validate()
            .map_err(|e| format!("invalid action: {e}"))?;
        if action_blocked(
            &action,
            &env_csv("SALVER_BLOCK_PACKAGES"),
            &env_csv("SALVER_BLOCK_SETTINGS"),
        ) {
            return Err(format!("blocked by policy: {}", action.audit_summary()));
        }
        match action.sensitivity() {
            Sensitivity::Approve => {
                let confirmed = args
                    .get("confirm")
                    .and_then(|c| c.as_bool())
                    .unwrap_or(false);
                if !confirmed {
                    return Err(format!(
                        "APPROVAL REQUIRED: {} is a sensitive action. Ask the user, and only re-call with \"confirm\": true after they explicitly approve.",
                        action.audit_summary()
                    ));
                }
                let human_ok = self.trust_confirm_flag || (self.confirm_sensitive)(&action);
                if !human_ok {
                    return Err(format!(
                        "approval denied for {}. A person at this computer must approve it.",
                        action.audit_summary()
                    ));
                }
            }
            Sensitivity::Notify => {
                eprintln!("salver: NOTIFY {}", action.audit_summary());
            }
            Sensitivity::Auto => {}
        }
        self.device
            .execute(&action)
            .map_err(|e| format!("device error: {e}"))?;
        let mut msg = format!("done: {}", action_to_json(&action));
        if matches!(action, Action::SendSms { .. }) {
            msg.push_str("\nnote: the SMS composer was opened on the phone; the message is not sent until someone taps Send.");
        }
        Ok(msg)
    }

    fn call_tool(&mut self, name: &str, args: &Json) -> Result<String, String> {
        let s = |k: &str| {
            args.get(k)
                .and_then(|v| v.as_str())
                .map(|v| v.to_string())
                .ok_or_else(|| format!("missing string argument: {k}"))
        };
        let i = |k: &str| -> Result<i32, String> {
            let v = args
                .get(k)
                .and_then(|v| v.as_i64())
                .ok_or_else(|| format!("missing integer argument: {k}"))?;
            i32::try_from(v).map_err(|_| format!("{k} out of range"))
        };
        match name {
            "salver_perceive" => {
                let screen = self
                    .device
                    .perceive()
                    .map_err(|e| format!("perceive failed: {e}"))?;
                Ok(render_screen(&screen))
            }
            "salver_tap" => self.gated(
                Action::Tap {
                    x: i("x")?,
                    y: i("y")?,
                },
                args,
            ),
            "salver_tap_text" => {
                let needle = s("text")?;
                let screen = self
                    .device
                    .perceive()
                    .map_err(|e| format!("perceive failed: {e}"))?;
                let (x, y) = screen
                    .find_tap_point(&needle)
                    .ok_or_else(|| format!("no element containing '{needle}' on screen"))?;
                self.gated(Action::Tap { x, y }, args)
            }
            "salver_swipe" => {
                let ms = match args.get("ms").and_then(|v| v.as_i64()) {
                    Some(v) if v >= 0 => v as u64,
                    Some(_) => return Err("ms must be >= 0".into()),
                    None => 300,
                };
                self.gated(
                    Action::Swipe {
                        x1: i("x1")?,
                        y1: i("y1")?,
                        x2: i("x2")?,
                        y2: i("y2")?,
                        ms,
                    },
                    args,
                )
            }
            "salver_type" => self.gated(Action::TypeText { text: s("text")? }, args),
            "salver_key" => self.gated(Action::Key { name: s("name")? }, args),
            "salver_launch_app" => self.gated(
                Action::LaunchApp {
                    package: s("package")?,
                },
                args,
            ),
            "salver_open_url" => self.gated(Action::OpenUrl { url: s("url")? }, args),
            "salver_call" => self.gated(
                Action::Call {
                    number: s("number")?,
                },
                args,
            ),
            "salver_send_sms" => self.gated(
                Action::SendSms {
                    number: s("number")?,
                    body: s("body")?,
                },
                args,
            ),
            "salver_set_setting" => self.gated(
                Action::SetSetting {
                    key: s("key")?,
                    value: s("value")?,
                },
                args,
            ),
            "salver_install_apk" => self.gated(Action::InstallApk { path: s("path")? }, args),
            "salver_uninstall_app" => self.gated(
                Action::UninstallApp {
                    package: s("package")?,
                },
                args,
            ),
            "salver_delete_file" => self.gated(Action::DeleteFile { path: s("path")? }, args),
            "salver_screenshot" => {
                let png = self
                    .device
                    .runner
                    .run_binary(&["exec-out", "screencap", "-p"])
                    .map_err(|e| format!("screenshot failed: {e}"))?;
                Ok(format!(
                    "screenshot captured: {} bytes (PNG). Images are not redacted and may still show secrets.\nBase64:\n{}",
                    png.len(), base64_encode(&png)
                ))
            }
            "salver_run_goal" => {
                let goal = s("goal")?;
                let transport = agent_android_bridge::CurlTransport::from_env()
                    .map_err(|e| format!("cannot plan: {e}"))?;
                let planner = LlmPlanner {
                    transport,
                    parse: agent_android_bridge::action_from_json,
                    model_hint: "env".into(),
                };
                // A fresh device handle for the agent (the runner is stateless).
                let serial = std::env::var("SALVER_ADB_SERIAL")
                    .ok()
                    .filter(|x| !x.is_empty());
                let device = AdbDevice {
                    runner: RealAdb { serial },
                };
                let mut agent = Agent::new(device, planner, env_guard(DenySensitive));
                agent.max_steps = 25;
                Ok(format!("run outcome: {}", agent.run(&goal)))
            }
            other => Err(format!("unknown tool: {other}")),
        }
    }
}

pub fn render_screen(screen: &ScreenState) -> String {
    let mut out = format!(
        "App: {}\nVisible text:\n{}",
        screen.package,
        screen.visible_text()
    );
    if let Some(root) = &screen.root {
        out.push_str("\nTappable elements (text @ center):\n");
        collect_tappable(root, &mut out, 0);
    }
    out
}

fn collect_tappable(node: &UiNode, out: &mut String, depth: usize) {
    if depth > MAX_TREE_DEPTH {
        return;
    }
    if node.clickable {
        let label = if !node.text.is_empty() {
            node.text.clone()
        } else {
            node.content_desc.clone()
        };
        let label = redact_fragment(&label);
        if !label.is_empty() && label != "••••" && label != "[redacted line]" {
            let (x, y) = node.center();
            out.push_str(&format!("- {label} @ ({x},{y})\n"));
        }
    }
    for c in &node.children {
        collect_tappable(c, out, depth + 1);
    }
}

fn env_csv(name: &str) -> Vec<String> {
    std::env::var(name)
        .unwrap_or_default()
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

fn env_guard<A: Approver>(inner: A) -> GuardedApprover<A> {
    let mut guard = GuardedApprover::new(inner);
    guard.blocked_packages = env_csv("SALVER_BLOCK_PACKAGES");
    guard.blocked_setting_keys = env_csv("SALVER_BLOCK_SETTINGS");
    guard
}

fn must_i32(s: &str) -> Result<i32, String> {
    s.parse::<i32>().map_err(|_| format!("not an integer: {s}"))
}

fn tty_confirm_action(action: &Action) -> bool {
    tty_confirm(&format!(
        "SALVER APPROVAL REQUIRED: {}\nType yes to run this on the phone.",
        action.audit_summary()
    ))
}

fn tty_confirm(prompt: &str) -> bool {
    let path = if cfg!(windows) { "CON" } else { "/dev/tty" };
    let file = match std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)
    {
        Ok(f) => f,
        Err(_) => return false,
    };
    let mut writer = match file.try_clone() {
        Ok(w) => w,
        Err(_) => return false,
    };
    use std::io::Write;
    if writeln!(writer, "\n{prompt}\n").is_err() || writer.flush().is_err() {
        return false;
    }
    let (tx, rx) = std::sync::mpsc::channel();
    let mut reader = std::io::BufReader::new(file);
    std::thread::spawn(move || {
        use std::io::BufRead;
        let mut line = String::new();
        let _ = reader.read_line(&mut line);
        let _ = tx.send(line);
    });
    match rx.recv_timeout(std::time::Duration::from_secs(120)) {
        Ok(line) => line.trim().eq_ignore_ascii_case("yes"),
        Err(_) => false,
    }
}

fn resolve_http_token() -> Result<String, String> {
    if let Ok(token) = std::env::var("SALVER_HTTP_TOKEN") {
        if token_ok(&token) {
            return Ok(token);
        }
        return Err("SALVER_HTTP_TOKEN must be at least 16 characters of [A-Za-z0-9_-]".into());
    }
    random_token()
}

fn token_ok(token: &str) -> bool {
    token.len() >= 16
        && token
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn random_token() -> Result<String, String> {
    let mut buf = [0u8; 32];
    getrandom::getrandom(&mut buf).map_err(|e| format!("could not generate HTTP token: {e}"))?;
    let mut out = String::with_capacity(buf.len() * 2);
    for byte in buf {
        use std::fmt::Write as _;
        let _ = write!(out, "{byte:02x}");
    }
    Ok(out)
}

pub fn host_is_loopback(host_header: &str) -> bool {
    let host = host_header.trim();
    if host.is_empty() {
        return false;
    }
    let name = if let Some(rest) = host.strip_prefix('[') {
        rest.split(']').next().unwrap_or("")
    } else {
        host.split(':').next().unwrap_or("")
    };
    matches!(name, "localhost" | "127.0.0.1" | "::1")
}

pub fn authorize_header(value: &str, token: &str) -> bool {
    let Some(presented) = value.trim().strip_prefix("Bearer ") else {
        return false;
    };
    if presented.len() != token.len() || token.is_empty() {
        return false;
    }
    let mut diff = 0u8;
    for (a, b) in presented.bytes().zip(token.bytes()) {
        diff |= a ^ b;
    }
    diff == 0
}

fn header_value<'a>(headers: &'a str, name: &str) -> Option<&'a str> {
    for line in headers.lines() {
        if let Some((k, v)) = line.split_once(':') {
            if k.eq_ignore_ascii_case(name) {
                return Some(v.trim());
            }
        }
    }
    None
}

fn reason_phrase(status: u16) -> &'static str {
    match status {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        _ => "Error",
    }
}

fn read_http_request(
    stream: &mut std::net::TcpStream,
) -> Result<(String, String, String, String), String> {
    use std::io::Read;
    let mut buf = Vec::new();
    let mut tmp = [0u8; 4096];
    let header_end = loop {
        if buf.len() > 64 * 1024 {
            return Err("headers too large".into());
        }
        let n = stream.read(&mut tmp).map_err(|e| e.to_string())?;
        if n == 0 {
            return Err("incomplete request".into());
        }
        buf.extend_from_slice(&tmp[..n]);
        if let Some(pos) = find_slice(&buf, b"\r\n\r\n") {
            break pos;
        }
    };
    let head = String::from_utf8_lossy(&buf[..header_end]).to_string();
    let mut body = buf[header_end + 4..].to_vec();
    let need = content_length(&head).unwrap_or(0);
    if need > 1024 * 1024 {
        return Err("body too large".into());
    }
    while body.len() < need {
        let n = stream.read(&mut tmp).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&tmp[..n]);
        if body.len() > 1024 * 1024 {
            return Err("body too large".into());
        }
    }
    if body.len() < need {
        return Err("incomplete body".into());
    }
    let body = String::from_utf8_lossy(&body[..need]).into_owned();
    let request_line = head.lines().next().unwrap_or("");
    let mut seg = request_line.split_whitespace();
    let method = seg.next().unwrap_or("").to_string();
    let path = seg.next().unwrap_or("").to_string();
    Ok((method, path, head, body))
}

fn content_length(headers: &str) -> Option<usize> {
    header_value(headers, "content-length")?.parse().ok()
}

fn find_slice(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

pub fn base64_encode(data: &[u8]) -> String {
    const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((data.len() + 2) / 3 * 4);
    for chunk in data.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            T[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            T[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_known_values() {
        assert_eq!(base64_encode(b""), "");
        assert_eq!(base64_encode(b"f"), "Zg==");
        assert_eq!(base64_encode(b"fo"), "Zm8=");
        assert_eq!(base64_encode(b"foo"), "Zm9v");
        assert_eq!(base64_encode(b"hello"), "aGVsbG8=");
    }

    fn test_server() -> Server {
        Server {
            device: AdbDevice {
                runner: RealAdb { serial: None },
            },
            trust_confirm_flag: false,
            confirm_sensitive: |_action| false,
            http_token: "0123456789abcdef".into(),
        }
    }

    #[test]
    fn http_api_shapes() {
        let mut srv = test_server();
        let (code, body) = srv.handle_http("GET", "/health", "");
        assert_eq!(code, 200);
        assert!(body.contains("\"ok\":true"));
        let (code, body) = srv.handle_http("GET", "/tools/openai.json", "");
        assert_eq!(code, 200);
        let parsed = parse_json(&body).unwrap();
        assert_eq!(parsed.as_arr().unwrap().len(), TOOLS.len());
        let (code, body) = srv.handle_http("GET", "/tools/anthropic.json", "");
        assert_eq!(code, 200);
        assert!(parse_json(&body).is_ok());
        let (code, body) = srv.handle_http("GET", "/openapi.json", "");
        assert_eq!(code, 200);
        assert!(body.contains("callTool"));
        let (code, _) = srv.handle_http("GET", "/nope", "");
        assert_eq!(code, 404);
        // Sensitive tool over HTTP without confirm must be refused by the gate.
        let (code, body) = srv.handle_http(
            "POST",
            "/call",
            "{\"tool\":\"salver_call\",\"arguments\":{\"number\":\"123\"}}",
        );
        assert_eq!(code, 400);
        assert!(body.contains("APPROVAL REQUIRED"));
        // confirm=true from the caller is not approval. The injected approver denies.
        let (code, body) = srv.handle_http(
            "POST",
            "/call",
            "{\"tool\":\"salver_call\",\"arguments\":{\"number\":\"123\",\"confirm\":true}}",
        );
        assert_eq!(code, 400);
        assert!(body.contains("approval denied"));
        assert!(!body.contains("device error"));
    }

    #[test]
    fn http_auth_and_host_checks() {
        assert!(host_is_loopback("127.0.0.1:8930"));
        assert!(host_is_loopback("localhost"));
        assert!(host_is_loopback("[::1]:8930"));
        assert!(!host_is_loopback("evil.example"));
        assert!(!host_is_loopback(""));
        let token = "0123456789abcdef";
        assert!(authorize_header("Bearer 0123456789abcdef", token));
        assert!(!authorize_header("Bearer 0123456789abcdee", token));
        assert!(!authorize_header("0123456789abcdef", token));
        let mut srv = test_server();
        let (code, _) = srv.dispatch_http("GET", "/health", "Host: 127.0.0.1:8930", "");
        assert_eq!(code, 401);
        let headers = "Host: 127.0.0.1:8930\r\nAuthorization: Bearer 0123456789abcdef\r\n";
        let (code, body) = srv.dispatch_http("GET", "/health", headers, "");
        assert_eq!(code, 200);
        assert!(body.contains("\"ok\":true"));
        let (code, _) = srv.dispatch_http(
            "GET",
            "/health",
            "Host: evil.example\r\nAuthorization: Bearer 0123456789abcdef\r\n",
            "",
        );
        assert_eq!(code, 403);
        let (code, _) = srv.dispatch_http(
            "POST", "/call",
            "Host: 127.0.0.1\r\nOrigin: https://evil.example\r\nAuthorization: Bearer 0123456789abcdef\r\n",
            "{}",
        );
        assert_eq!(code, 403);
    }

    #[test]
    fn mcp_parse_error_is_jsonrpc() {
        let mut srv = test_server();
        let reply = srv.handle("{").unwrap();
        assert!(reply.contains("-32700"));
        assert!(reply.contains("\"id\":null"));
    }

    #[test]
    fn perception_redacts_otp() {
        let screen = ScreenState {
            package: "com.example.app".into(),
            root: Some(UiNode {
                text: "code 482916".into(),
                clickable: true,
                bounds: (0, 0, 10, 10),
                ..Default::default()
            }),
            ..Default::default()
        };
        let rendered = render_screen(&screen);
        assert!(!rendered.contains("482916"));
        assert!(rendered.contains("com.example.app"));
    }

    #[test]
    fn tools_list_has_all_tools() {
        let list = tools_list_json();
        for (name, _, _) in TOOLS {
            assert!(list.contains(name), "missing {name}");
        }
        assert!(parse_json(&list).is_ok());
    }
}
