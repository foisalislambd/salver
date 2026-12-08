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
    let serial = std::env::var("SALVER_ADB_SERIAL").ok().filter(|s| !s.is_empty());
    let mut server = Server { device: AdbDevice { runner: RealAdb { serial } } };
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    for line in stdin.lock().lines() {
        let line = match line { Ok(l) => l, Err(_) => break };
        if line.trim().is_empty() { continue; }
        if let Some(reply) = server.handle(&line) {
            writeln!(stdout, "{reply}").ok();
            stdout.flush().ok();
        }
    }
}

struct Server {
    device: AdbDevice<RealAdb>,
}

fn text_result(text: &str, is_error: bool) -> String {
    format!(
        "{{\"content\":[{{\"type\":\"text\",\"text\":\"{}\"}}],\"isError\":{}}}",
        escape_json(text), is_error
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
    ("salver_call", "Call a number. SENSITIVE: requires confirm=true (only after the user approves).", "{\"number\":{\"type\":\"string\"},\"confirm\":{\"type\":\"boolean\"}}"),
    ("salver_send_sms", "Send an SMS. SENSITIVE: requires confirm=true.", "{\"number\":{\"type\":\"string\"},\"body\":{\"type\":\"string\"},\"confirm\":{\"type\":\"boolean\"}}"),
    ("salver_set_setting", "Change a device setting via adb settings (system./global./secure. prefix, default system.).", "{\"key\":{\"type\":\"string\"},\"value\":{\"type\":\"string\"}}"),
    ("salver_install_apk", "Install an APK file from this computer. SENSITIVE: requires confirm=true.", "{\"path\":{\"type\":\"string\"},\"confirm\":{\"type\":\"boolean\"}}"),
    ("salver_uninstall_app", "Uninstall an app. SENSITIVE: requires confirm=true.", "{\"package\":{\"type\":\"string\"},\"confirm\":{\"type\":\"boolean\"}}"),
    ("salver_delete_file", "Delete a file on the phone. SENSITIVE: requires confirm=true.", "{\"path\":{\"type\":\"string\"},\"confirm\":{\"type\":\"boolean\"}}"),
    ("salver_screenshot", "Take a screenshot of the phone (returns a PNG image).", "{}"),
    ("salver_run_goal", "Run a whole natural-language goal with the LLM planner (needs SALVER_LLM_API_KEY). Sensitive steps stop with NeedUser by design.", "{\"goal\":{\"type\":\"string\"}}"),
];

fn tools_list_json() -> String {
    let mut out = String::from("{\"tools\":[");
    for (i, (name, desc, props)) in TOOLS.iter().enumerate() {
        if i > 0 { out.push(','); }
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
        let req = parse_json(line).ok()?;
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

    /// The safety gate, identical in spirit to the on-device agent:
    /// validate -> classify -> Approve actions need confirm=true.
    fn gated(&mut self, action: Action, args: &Json) -> Result<String, String> {
        action.validate().map_err(|e| format!("invalid action: {e}"))?;
        if action.sensitivity() == Sensitivity::Approve {
            let confirmed = args.get("confirm").and_then(|c| c.as_bool()).unwrap_or(false);
            if !confirmed {
                return Err(format!(
                    "APPROVAL REQUIRED: {action:?} is a sensitive action. Ask the user, and only re-call with \"confirm\": true after they explicitly approve."
                ));
            }
        }
        self.device.execute(&action).map_err(|e| format!("device error: {e}"))?;
        Ok(format!("done: {}", action_to_json(&action)))
    }

    fn call_tool(&mut self, name: &str, args: &Json) -> Result<String, String> {
        let s = |k: &str| args.get(k).and_then(|v| v.as_str()).map(|v| v.to_string())
            .ok_or_else(|| format!("missing string argument: {k}"));
        let i = |k: &str| args.get(k).and_then(|v| v.as_i64())
            .ok_or_else(|| format!("missing integer argument: {k}"));
        match name {
            "salver_perceive" => {
                let screen = self.device.perceive().map_err(|e| format!("perceive failed: {e}"))?;
                let mut out = format!("App: {}\nVisible text:\n{}", screen.package, screen.visible_text());
                if let Some(root) = &screen.root {
                    out.push_str("\nTappable elements (text @ center):\n");
                    collect_tappable(root, &mut out);
                }
                Ok(out)
            }
            "salver_tap" => self.gated(Action::Tap { x: i("x")? as i32, y: i("y")? as i32 }, args),
            "salver_tap_text" => {
                let needle = s("text")?;
                let screen = self.device.perceive().map_err(|e| format!("perceive failed: {e}"))?;
                let (x, y) = screen.find_tap_point(&needle)
                    .ok_or_else(|| format!("no element containing '{needle}' on screen"))?;
                self.gated(Action::Tap { x, y }, args)
            }
            "salver_swipe" => self.gated(Action::Swipe {
                x1: i("x1")? as i32, y1: i("y1")? as i32,
                x2: i("x2")? as i32, y2: i("y2")? as i32,
                ms: args.get("ms").and_then(|v| v.as_i64()).unwrap_or(300) as u64,
            }, args),
            "salver_type" => self.gated(Action::TypeText { text: s("text")? }, args),
            "salver_key" => self.gated(Action::Key { name: s("name")? }, args),
            "salver_launch_app" => self.gated(Action::LaunchApp { package: s("package")? }, args),
            "salver_open_url" => self.gated(Action::OpenUrl { url: s("url")? }, args),
            "salver_call" => self.gated(Action::Call { number: s("number")? }, args),
            "salver_send_sms" => self.gated(Action::SendSms { number: s("number")?, body: s("body")? }, args),
            "salver_set_setting" => self.gated(Action::SetSetting { key: s("key")?, value: s("value")? }, args),
            "salver_install_apk" => self.gated(Action::InstallApk { path: s("path")? }, args),
            "salver_uninstall_app" => self.gated(Action::UninstallApp { package: s("package")? }, args),
            "salver_delete_file" => self.gated(Action::DeleteFile { path: s("path")? }, args),
            "salver_screenshot" => {
                let png = self.device.runner.run_binary(&["exec-out", "screencap", "-p"])
                    .map_err(|e| format!("screenshot failed: {e}"))?;
                Ok(format!("screenshot captured: {} bytes (PNG). Base64:\n{}", png.len(), base64_encode(&png)))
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
                let serial = std::env::var("SALVER_ADB_SERIAL").ok().filter(|x| !x.is_empty());
                let device = AdbDevice { runner: RealAdb { serial } };
                let mut agent = Agent::new(device, planner, DenySensitive);
                agent.max_steps = 25;
                Ok(format!("run outcome: {}", agent.run(&goal)))
            }
            other => Err(format!("unknown tool: {other}")),
        }
    }
}

fn collect_tappable(node: &UiNode, out: &mut String) {
    if node.clickable {
        let label = if !node.text.is_empty() { node.text.clone() } else { node.content_desc.clone() };
        if !label.is_empty() {
            let (x, y) = node.center();
            out.push_str(&format!("- {label} @ ({x},{y})\n"));
        }
    }
    for c in &node.children {
        collect_tappable(c, out);
    }
}

pub fn base64_encode(data: &[u8]) -> String {
    const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((data.len() + 2) / 3 * 4);
    for chunk in data.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if chunk.len() > 2 { T[n as usize & 63] as char } else { '=' });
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

    #[test]
    fn tools_list_has_all_tools() {
        let list = tools_list_json();
        for (name, _, _) in TOOLS {
            assert!(list.contains(name), "missing {name}");
        }
        assert!(parse_json(&list).is_ok());
    }
}
