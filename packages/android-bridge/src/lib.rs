//! Rust side of the Android bridge. The Kotlin shell (apps/android) loads this
//! as a native library and calls in for planning/safety decisions; this crate
//! calls back out for perception (UI tree / screenshot) and gestures.
//!
//! The wire format is JSON (protocol v1), implemented here with a small
//! self-contained parser/encoder so the bridge has zero dependencies beyond
//! agent-core and every message can be unit-tested on a host machine.
//! JNI entry points (Phase 2, needs the NDK) will be thin wrappers over
//! `handle_message`.
use agent_core::{Action, ScreenState, Sensitivity, UiNode};

/// Wire format version between Kotlin shell and Rust core. Bump on breaking change.
pub const BRIDGE_PROTOCOL: u32 = 1;

pub fn classify(action: &Action) -> Sensitivity {
    action.sensitivity()
}
pub fn protocol() -> u32 {
    BRIDGE_PROTOCOL
}

pub fn sensitivity_name(s: Sensitivity) -> &'static str {
    match s {
        Sensitivity::Auto => "auto",
        Sensitivity::Notify => "notify",
        Sensitivity::Approve => "approve",
    }
}

// ---------- minimal JSON ----------
#[derive(Debug, Clone, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
}
impl Json {
    pub fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Obj(pairs) => pairs.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Json::Str(s) => Some(s),
            _ => None,
        }
    }
    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Json::Num(n) => i64_from_json_number(*n),
            _ => None,
        }
    }
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Json::Bool(b) => Some(*b),
            _ => None,
        }
    }
    pub fn as_arr(&self) -> Option<&Vec<Json>> {
        match self {
            Json::Arr(a) => Some(a),
            _ => None,
        }
    }
}

/// Nesting cap. Untrusted MCP, HTTP, and UI-tree payloads must not be able
/// to overflow the parser stack.
pub const MAX_JSON_DEPTH: usize = 64;

pub fn parse_json(input: &str) -> Result<Json, String> {
    let b = input.as_bytes();
    let mut p = Parser { b, i: 0, depth: 0 };
    p.ws();
    let v = p.value()?;
    p.ws();
    if p.i != b.len() {
        return Err(format!("trailing characters at {}", p.i));
    }
    Ok(v)
}
struct Parser<'a> {
    b: &'a [u8],
    i: usize,
    depth: usize,
}

fn i64_from_json_number(n: f64) -> Option<i64> {
    if !n.is_finite() || n.fract() != 0.0 {
        return None;
    }
    // f64 cannot represent every i64; reject anything outside the exact range.
    if !(-9_007_199_254_740_992.0..=9_007_199_254_740_992.0).contains(&n) {
        return None;
    }
    Some(n as i64)
}
impl Parser<'_> {
    fn ws(&mut self) {
        while self.i < self.b.len() && (self.b[self.i] as char).is_whitespace() {
            self.i += 1;
        }
    }
    fn peek(&self) -> Result<u8, String> {
        self.b
            .get(self.i)
            .copied()
            .ok_or_else(|| "unexpected end of input".to_string())
    }
    fn value(&mut self) -> Result<Json, String> {
        match self.peek()? {
            b'{' => self.object(),
            b'[' => self.array(),
            b'"' => Ok(Json::Str(self.string()?)),
            b't' => self.keyword("true", Json::Bool(true)),
            b'f' => self.keyword("false", Json::Bool(false)),
            b'n' => self.keyword("null", Json::Null),
            _ => self.number(),
        }
    }
    fn keyword(&mut self, word: &str, v: Json) -> Result<Json, String> {
        if self.b[self.i..].starts_with(word.as_bytes()) {
            self.i += word.len();
            Ok(v)
        } else {
            Err(format!("invalid literal at {}", self.i))
        }
    }
    fn object(&mut self) -> Result<Json, String> {
        if self.depth >= MAX_JSON_DEPTH {
            return Err("json nesting too deep".into());
        }
        self.depth += 1;
        let result = self.object_body();
        self.depth -= 1;
        result
    }
    fn object_body(&mut self) -> Result<Json, String> {
        self.i += 1;
        let mut pairs = Vec::new();
        self.ws();
        if self.peek()? == b'}' {
            self.i += 1;
            return Ok(Json::Obj(pairs));
        }
        loop {
            self.ws();
            let key = self.string()?;
            self.ws();
            if self.peek()? != b':' {
                return Err(format!("expected ':' at {}", self.i));
            }
            self.i += 1;
            self.ws();
            let val = self.value()?;
            pairs.push((key, val));
            self.ws();
            match self.peek()? {
                b',' => {
                    self.i += 1;
                }
                b'}' => {
                    self.i += 1;
                    return Ok(Json::Obj(pairs));
                }
                c => {
                    return Err(format!(
                        "expected ',' or '}}' at {}, got '{}'",
                        self.i, c as char
                    ))
                }
            }
        }
    }
    fn array(&mut self) -> Result<Json, String> {
        if self.depth >= MAX_JSON_DEPTH {
            return Err("json nesting too deep".into());
        }
        self.depth += 1;
        let result = self.array_body();
        self.depth -= 1;
        result
    }
    fn array_body(&mut self) -> Result<Json, String> {
        self.i += 1;
        let mut items = Vec::new();
        self.ws();
        if self.peek()? == b']' {
            self.i += 1;
            return Ok(Json::Arr(items));
        }
        loop {
            self.ws();
            items.push(self.value()?);
            self.ws();
            match self.peek()? {
                b',' => {
                    self.i += 1;
                }
                b']' => {
                    self.i += 1;
                    return Ok(Json::Arr(items));
                }
                c => {
                    return Err(format!(
                        "expected ',' or ']' at {}, got '{}'",
                        self.i, c as char
                    ))
                }
            }
        }
    }
    fn string(&mut self) -> Result<String, String> {
        if self.peek()? != b'"' {
            return Err(format!("expected string at {}", self.i));
        }
        self.i += 1;
        let mut out = String::new();
        loop {
            let c = self.peek()?;
            self.i += 1;
            match c {
                b'"' => return Ok(out),
                b'\\' => {
                    let e = self.peek()?;
                    self.i += 1;
                    match e {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'n' => out.push('\n'),
                        b't' => out.push('\t'),
                        b'r' => out.push('\r'),
                        b'b' => out.push('\u{0008}'),
                        b'f' => out.push('\u{000C}'),
                        b'u' => {
                            let cp = self.hex4()?;
                            if (0xD800..=0xDBFF).contains(&cp) {
                                // JSON encodes non-BMP characters as a surrogate pair.
                                if self.peek()? != b'\\' {
                                    return Err("lonely high surrogate".into());
                                }
                                self.i += 1;
                                if self.peek()? != b'u' {
                                    return Err("lonely high surrogate".into());
                                }
                                self.i += 1;
                                let low = self.hex4()?;
                                if !(0xDC00..=0xDFFF).contains(&low) {
                                    return Err("invalid surrogate pair".into());
                                }
                                let u = 0x10000 + (((cp - 0xD800) << 10) | (low - 0xDC00));
                                out.push(char::from_u32(u).unwrap_or('\u{FFFD}'));
                            } else if (0xDC00..=0xDFFF).contains(&cp) {
                                return Err("lonely low surrogate".into());
                            } else {
                                out.push(char::from_u32(cp).unwrap_or('\u{FFFD}'));
                            }
                        }
                        _ => return Err(format!("bad escape at {}", self.i)),
                    }
                }
                _ => {
                    // Consume the full UTF-8 sequence for this byte's lead.
                    let start = self.i - 1;
                    let len = utf8_len(self.b[start]);
                    let end = (start + len).min(self.b.len());
                    out.push_str(
                        std::str::from_utf8(&self.b[start..end]).map_err(|_| "invalid utf-8")?,
                    );
                    self.i = end;
                }
            }
        }
    }
    fn number(&mut self) -> Result<Json, String> {
        let start = self.i;
        while self.i < self.b.len()
            && matches!(
                self.b[self.i],
                b'0'..=b'9' | b'-' | b'+' | b'.' | b'e' | b'E'
            )
        {
            self.i += 1;
        }
        if start == self.i {
            return Err(format!("invalid value at {start}"));
        }
        let text = std::str::from_utf8(&self.b[start..self.i])
            .map_err(|_| format!("bad number at {start}"))?;
        text.parse::<f64>()
            .map(Json::Num)
            .map_err(|_| format!("bad number at {start}"))
    }
    fn hex4(&mut self) -> Result<u32, String> {
        let hex = self.b.get(self.i..self.i + 4).ok_or("bad \\u escape")?;
        let hex = std::str::from_utf8(hex).map_err(|_| "bad \\u escape")?;
        let cp = u32::from_str_radix(hex, 16).map_err(|_| "bad \\u escape")?;
        self.i += 4;
        Ok(cp)
    }
}
fn utf8_len(lead: u8) -> usize {
    if lead < 0x80 {
        1
    } else if lead >> 5 == 0b110 {
        2
    } else if lead >> 4 == 0b1110 {
        3
    } else {
        4
    }
}

pub fn escape_json(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

// ---------- protocol v1: screens in, actions out ----------
fn node_from_json(j: &Json) -> Result<UiNode, String> {
    node_from_json_at(j, 0)
}
fn node_from_json_at(j: &Json, depth: usize) -> Result<UiNode, String> {
    if depth > MAX_JSON_DEPTH {
        return Err("ui tree too deep".into());
    }
    let bounds = match j.get("bounds").and_then(|b| b.as_arr()) {
        Some(a) => {
            let g = |i: usize| -> Result<i32, String> {
                match a.get(i).and_then(|v| v.as_i64()) {
                    Some(v) => i32::try_from(v).map_err(|_| format!("bounds[{i}] out of range")),
                    None => Ok(0),
                }
            };
            (g(0)?, g(1)?, g(2)?, g(3)?)
        }
        None => (0, 0, 0, 0),
    };
    let children = match j.get("children").and_then(|v| v.as_arr()) {
        Some(a) => a
            .iter()
            .map(|c| node_from_json_at(c, depth + 1))
            .collect::<Result<Vec<_>, _>>()?,
        None => Vec::new(),
    };
    Ok(UiNode {
        text: j
            .get("text")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        content_desc: j
            .get("desc")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        class: j
            .get("class")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        package: j
            .get("package")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        clickable: j
            .get("clickable")
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
        editable: j.get("editable").and_then(|v| v.as_bool()).unwrap_or(false),
        bounds,
        children,
    })
}

/// Parse a screen message:
/// `{"package": "...", "activity": "...", "ocr": "...", "root": {node}}`
pub fn screen_from_json(input: &str) -> Result<ScreenState, String> {
    let j = parse_json(input)?;
    Ok(ScreenState {
        package: j
            .get("package")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        activity: j
            .get("activity")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        ocr_text: j
            .get("ocr")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        root: match j.get("root") {
            Some(root) => Some(node_from_json(root)?),
            None => None,
        },
        screenshot_png: None, // binary screenshots never travel as JSON
    })
}

/// Parse an action message, e.g. `{"type":"tap","x":10,"y":20}`.
pub fn action_from_json(input: &str) -> Result<Action, String> {
    let j = parse_json(input)?;
    action_from_value(&j)
}
fn json_i32(j: &Json, k: &str) -> Result<i32, String> {
    let v = json_i64(j, k)?;
    i32::try_from(v).map_err(|_| format!("{k} out of range: {v}"))
}
fn json_u64(j: &Json, k: &str) -> Result<u64, String> {
    let v = json_i64(j, k)?;
    if v < 0 {
        return Err(format!("{k} must be >= 0"));
    }
    Ok(v as u64)
}
fn json_i64(j: &Json, k: &str) -> Result<i64, String> {
    match j.get(k) {
        None => Err(format!("missing {k}")),
        Some(Json::Num(n)) => {
            i64_from_json_number(*n).ok_or_else(|| format!("{k} is not an integer in range"))
        }
        Some(_) => Err(format!("{k} is not a number")),
    }
}

fn action_from_value(j: &Json) -> Result<Action, String> {
    let ty = j
        .get("type")
        .and_then(|v| v.as_str())
        .ok_or("missing action type")?;
    let s = |k: &str| {
        j.get(k)
            .and_then(|v| v.as_str())
            .map(|v| v.to_string())
            .ok_or_else(|| format!("missing {k}"))
    };
    let a = match ty {
        "tap" => Action::Tap {
            x: json_i32(j, "x")?,
            y: json_i32(j, "y")?,
        },
        "long_press" => Action::LongPress {
            x: json_i32(j, "x")?,
            y: json_i32(j, "y")?,
            ms: json_u64(j, "ms")?,
        },
        "swipe" => Action::Swipe {
            x1: json_i32(j, "x1")?,
            y1: json_i32(j, "y1")?,
            x2: json_i32(j, "x2")?,
            y2: json_i32(j, "y2")?,
            ms: json_u64(j, "ms")?,
        },
        "type_text" => Action::TypeText { text: s("text")? },
        "key" => Action::Key { name: s("name")? },
        "launch_app" => Action::LaunchApp {
            package: s("package")?,
        },
        "open_url" => Action::OpenUrl { url: s("url")? },
        "call" => Action::Call {
            number: s("number")?,
        },
        "send_sms" => Action::SendSms {
            number: s("number")?,
            body: s("body")?,
        },
        "set_setting" => Action::SetSetting {
            key: s("key")?,
            value: s("value")?,
        },
        "install_apk" => Action::InstallApk { path: s("path")? },
        "uninstall_app" => Action::UninstallApp {
            package: s("package")?,
        },
        "delete_file" => Action::DeleteFile { path: s("path")? },
        "wait" => Action::Wait {
            ms: json_u64(j, "ms")?,
        },
        "done" => Action::Done {
            summary: s("summary")?,
        },
        "need_user" => Action::NeedUser {
            reason: s("reason")?,
        },
        other => return Err(format!("unknown action type: {other}")),
    };
    a.validate()?;
    Ok(a)
}

/// Serialize an action for the Kotlin shell to execute.
pub fn action_to_json(a: &Action) -> String {
    let body = match a {
        Action::Tap { x, y } => format!("\"type\":\"tap\",\"x\":{x},\"y\":{y}"),
        Action::LongPress { x, y, ms } => {
            format!("\"type\":\"long_press\",\"x\":{x},\"y\":{y},\"ms\":{ms}")
        }
        Action::Swipe { x1, y1, x2, y2, ms } => format!(
            "\"type\":\"swipe\",\"x1\":{x1},\"y1\":{y1},\"x2\":{x2},\"y2\":{y2},\"ms\":{ms}"
        ),
        Action::TypeText { text } => {
            format!("\"type\":\"type_text\",\"text\":\"{}\"", escape_json(text))
        }
        Action::Key { name } => format!("\"type\":\"key\",\"name\":\"{}\"", escape_json(name)),
        Action::LaunchApp { package } => format!(
            "\"type\":\"launch_app\",\"package\":\"{}\"",
            escape_json(package)
        ),
        Action::OpenUrl { url } => {
            format!("\"type\":\"open_url\",\"url\":\"{}\"", escape_json(url))
        }
        Action::Call { number } => {
            format!("\"type\":\"call\",\"number\":\"{}\"", escape_json(number))
        }
        Action::SendSms { number, body } => format!(
            "\"type\":\"send_sms\",\"number\":\"{}\",\"body\":\"{}\"",
            escape_json(number),
            escape_json(body)
        ),
        Action::SetSetting { key, value } => format!(
            "\"type\":\"set_setting\",\"key\":\"{}\",\"value\":\"{}\"",
            escape_json(key),
            escape_json(value)
        ),
        Action::InstallApk { path } => format!(
            "\"type\":\"install_apk\",\"path\":\"{}\"",
            escape_json(path)
        ),
        Action::UninstallApp { package } => format!(
            "\"type\":\"uninstall_app\",\"package\":\"{}\"",
            escape_json(package)
        ),
        Action::DeleteFile { path } => format!(
            "\"type\":\"delete_file\",\"path\":\"{}\"",
            escape_json(path)
        ),
        Action::Wait { ms } => format!("\"type\":\"wait\",\"ms\":{ms}"),
        Action::Done { summary } => {
            format!("\"type\":\"done\",\"summary\":\"{}\"", escape_json(summary))
        }
        Action::NeedUser { reason } => format!(
            "\"type\":\"need_user\",\"reason\":\"{}\"",
            escape_json(reason)
        ),
    };
    format!("{{{body}}}")
}

/// One entry point for the shell: JSON in, JSON out.
/// - `{"op":"classify","action":{...}}` -> `{"sensitivity":"approve"}`
/// - `{"op":"find","screen":{...},"needle":"Settings"}` -> `{"found":true,"x":..,"y":..}`
/// - `{"op":"visible_text","screen":{...}}` -> `{"text":"..."}`
pub fn handle_message(input: &str) -> Result<String, String> {
    let j = parse_json(input)?;
    match j.get("op").and_then(|v| v.as_str()).ok_or("missing op")? {
        "classify" => {
            let a = action_from_value(j.get("action").ok_or("missing action")?)?;
            Ok(format!(
                "{{\"sensitivity\":\"{}\"}}",
                sensitivity_name(classify(&a))
            ))
        }
        "find" => {
            let screen_j = j.get("screen").ok_or("missing screen")?;
            let screen = screen_from_json(&value_to_json(screen_j))?;
            let needle = j
                .get("needle")
                .and_then(|v| v.as_str())
                .ok_or("missing needle")?;
            match screen.find_tap_point(needle) {
                Some((x, y)) => Ok(format!("{{\"found\":true,\"x\":{x},\"y\":{y}}}")),
                None => Ok("{\"found\":false}".to_string()),
            }
        }
        "visible_text" => {
            let screen_j = j.get("screen").ok_or("missing screen")?;
            let screen = screen_from_json(&value_to_json(screen_j))?;
            Ok(format!(
                "{{\"text\":\"{}\"}}",
                escape_json(&screen.visible_text())
            ))
        }
        other => Err(format!("unknown op: {other}")),
    }
}

/// Re-serialize a parsed Json value (used to feed sub-objects back through
/// the string-based parsers above).
pub fn value_to_json(j: &Json) -> String {
    match j {
        Json::Null => "null".to_string(),
        Json::Bool(b) => b.to_string(),
        Json::Num(n) => {
            if n.fract() == 0.0 && n.is_finite() {
                format!("{}", *n as i64)
            } else {
                format!("{n}")
            }
        }
        Json::Str(s) => format!("\"{}\"", escape_json(s)),
        Json::Arr(a) => format!(
            "[{}]",
            a.iter().map(value_to_json).collect::<Vec<_>>().join(",")
        ),
        Json::Obj(pairs) => format!(
            "{{{}}}",
            pairs
                .iter()
                .map(|(k, v)| format!("\"{}\":{}", escape_json(k), value_to_json(v)))
                .collect::<Vec<_>>()
                .join(",")
        ),
    }
}

// ---------- shared LLM transport (desktop tools) ----------
/// OpenAI-compatible chat-completions transport via curl, shared by the CLI
/// and the MCP server. The API key never leaves the user's environment.
/// Env: SALVER_LLM_ENDPOINT (default https://api.openai.com/v1/chat/completions),
///      SALVER_LLM_MODEL (default gpt-4o-mini), SALVER_LLM_API_KEY (required).
pub struct CurlTransport {
    pub endpoint: String,
    pub model: String,
    pub key: String,
}
impl CurlTransport {
    pub fn from_env() -> Result<Self, String> {
        let key = std::env::var("SALVER_LLM_API_KEY")
            .ok()
            .filter(|k| !k.is_empty())
            .ok_or("SALVER_LLM_API_KEY is not set")?;
        Ok(Self {
            endpoint: std::env::var("SALVER_LLM_ENDPOINT")
                .unwrap_or_else(|_| "https://api.openai.com/v1/chat/completions".into()),
            model: std::env::var("SALVER_LLM_MODEL").unwrap_or_else(|_| "gpt-4o-mini".into()),
            key,
        })
    }
}
impl agent_core::LlmTransport for CurlTransport {
    fn complete(&mut self, prompt: &str) -> Result<String, String> {
        use std::io::Write;
        use std::process::{Command, Stdio};
        // The key must not appear on the curl argv (it shows up in `ps`).
        if self
            .key
            .chars()
            .any(|c| c.is_control() || c == '"' || c == '\\')
        {
            return Err(
                "SALVER_LLM_API_KEY contains characters that cannot be passed safely".into(),
            );
        }
        if self
            .endpoint
            .chars()
            .any(|c| c.is_control() || c.is_whitespace())
            || self.endpoint.is_empty()
        {
            return Err("SALVER_LLM_ENDPOINT is not a usable URL".into());
        }
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let cfg_path =
            std::env::temp_dir().join(format!("salver-llm-{}-{nanos}.cfg", std::process::id()));
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let cfg_result = (|| -> Result<(), String> {
            let mut file = opts.open(&cfg_path).map_err(|e| e.to_string())?;
            writeln!(file, "header = \"Authorization: Bearer {}\"", self.key)
                .map_err(|e| e.to_string())?;
            Ok(())
        })();
        if let Err(e) = cfg_result {
            let _ = std::fs::remove_file(&cfg_path);
            return Err(e);
        }
        let body = format!(
            "{{\"model\":\"{}\",\"messages\":[{{\"role\":\"user\",\"content\":\"{}\"}}],\"temperature\":0}}",
            escape_json(&self.model),
            escape_json(prompt),
        );
        let mut child = Command::new("curl")
            .args(["-sS", "--config"])
            .arg(&cfg_path)
            .args([
                "-X",
                "POST",
                &self.endpoint,
                "-H",
                "Content-Type: application/json",
                "-d",
                "@-",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("curl spawn failed: {e}"))?;
        let write_result = (|| -> Result<(), String> {
            let mut stdin = child
                .stdin
                .take()
                .ok_or_else(|| "curl stdin missing".to_string())?;
            stdin
                .write_all(body.as_bytes())
                .map_err(|e| e.to_string())?;
            Ok(())
        })();
        if let Err(e) = write_result {
            let _ = child.kill();
            let _ = child.wait();
            let _ = std::fs::remove_file(&cfg_path);
            return Err(e);
        }
        let out = child.wait_with_output();
        let _ = std::fs::remove_file(&cfg_path);
        let out = out.map_err(|e| e.to_string())?;
        if !out.status.success() {
            return Err(format!(
                "llm http failed: {}",
                String::from_utf8_lossy(&out.stderr)
            ));
        }
        let text = String::from_utf8_lossy(&out.stdout).to_string();
        let j = parse_json(&text).map_err(|e| format!("llm reply not json: {e}"))?;
        let content = j
            .get("choices")
            .and_then(|c| c.as_arr())
            .and_then(|a| a.first())
            .and_then(|c| c.get("message"))
            .and_then(|m| m.get("content"))
            .and_then(|c| c.as_str())
            .ok_or("llm reply missing choices[0].message.content")?;
        Ok(content.to_string())
    }
}

// ---------- JNI entry points (called from Kotlin NativeBridge) ----------
// Thin wrappers over handle_message: JSON string in, JSON string out.
// Errors come back as {"error":"..."} JSON rather than a thrown exception,
// so the shell has exactly one failure channel to handle.
#[no_mangle]
pub extern "system" fn Java_dev_salver_app_NativeBridge_handleMessage(
    mut env: jni::JNIEnv,
    _class: jni::objects::JClass,
    input: jni::objects::JString,
) -> jni::sys::jstring {
    let text: String = env.get_string(&input).map(|s| s.into()).unwrap_or_default();
    let out = match handle_message(&text) {
        Ok(r) => r,
        Err(e) => format!("{{\"error\":\"{}\"}}", escape_json(&e)),
    };
    match env.new_string(out) {
        Ok(s) => s.into_raw(),
        Err(_) => std::ptr::null_mut(),
    }
}

#[no_mangle]
pub extern "system" fn Java_dev_salver_app_NativeBridge_protocolVersion(
    _env: jni::JNIEnv,
    _class: jni::objects::JClass,
) -> jni::sys::jint {
    BRIDGE_PROTOCOL as jni::sys::jint
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn protocol_is_v1() {
        assert_eq!(protocol(), 1);
    }
    #[test]
    fn bridge_uses_core_safety() {
        assert_eq!(
            classify(&Action::DeleteFile { path: "/x".into() }),
            Sensitivity::Approve
        );
        assert_eq!(classify(&Action::Tap { x: 1, y: 1 }), Sensitivity::Auto);
    }
    const SCREEN: &str = r#"{"package":"com.android.settings","activity":"Settings","root":{"text":"","children":[{"text":"Wi-Fi","desc":"Wi-Fi settings","clickable":true,"bounds":[0,100,1080,300]}]}}"#;
    #[test]
    fn parses_screen_and_finds_tap_point() {
        let s = screen_from_json(SCREEN).unwrap();
        assert_eq!(s.package, "com.android.settings");
        assert_eq!(s.find_tap_point("wi-fi"), Some((540, 200)));
    }
    #[test]
    fn action_roundtrip() {
        let a = Action::SendSms {
            number: "+123".into(),
            body: "hi \"there\"\n".into(),
        };
        let back = action_from_json(&action_to_json(&a)).unwrap();
        assert_eq!(a, back);
    }
    #[test]
    fn rejects_bad_actions() {
        assert!(action_from_json(r#"{"type":"tap","x":-1,"y":5}"#).is_err()); // validate()
        assert!(action_from_json(r#"{"type":"explode"}"#).is_err());
        assert!(action_from_json("{not json").is_err());
    }
    #[test]
    fn handle_classify_and_find() {
        let r =
            handle_message(r#"{"op":"classify","action":{"type":"call","number":"123"}}"#).unwrap();
        assert_eq!(r, r#"{"sensitivity":"approve"}"#);
        let msg = format!(r#"{{"op":"find","screen":{SCREEN},"needle":"Wi-Fi"}}"#);
        assert_eq!(
            handle_message(&msg).unwrap(),
            r#"{"found":true,"x":540,"y":200}"#
        );
    }
    #[test]
    fn llm_planner_uses_bridge_parser() {
        use agent_core::{LlmPlanner, LlmTransport, Planner};
        struct Fake;
        impl LlmTransport for Fake {
            fn complete(&mut self, _p: &str) -> Result<String, String> {
                Ok(r#"{"type":"tap","x":540,"y":200}"#.to_string())
            }
        }
        let mut planner = LlmPlanner {
            transport: Fake,
            parse: action_from_json,
            model_hint: "fake".into(),
        };
        let screen = screen_from_json(SCREEN).unwrap();
        let a = planner.next_action("tap wifi", &[], &screen).unwrap();
        assert_eq!(a, Action::Tap { x: 540, y: 200 });
    }
    #[test]
    fn json_unicode_and_escapes() {
        let v = parse_json(r#"{"a":"héllo \u0041\n"}"#).unwrap();
        assert_eq!(v.get("a").unwrap().as_str().unwrap(), "héllo A\n");
        assert_eq!(value_to_json(&v), "{\"a\":\"héllo A\\n\"}");
    }
    #[test]
    fn json_surrogate_pair_and_depth_limit() {
        let v = parse_json(r#""\uD83D\uDE00""#).unwrap();
        assert_eq!(v.as_str().unwrap(), "😀");
        assert!(parse_json(r#""\uD800""#).is_err());
        let deep = "[".repeat(MAX_JSON_DEPTH + 2) + &"]".repeat(MAX_JSON_DEPTH + 2);
        assert!(parse_json(&deep).unwrap_err().contains("too deep"));
    }
    #[test]
    fn rejects_non_integers_and_wrapping_coordinates() {
        assert!(action_from_json(r#"{"type":"tap","x":1.5,"y":2}"#).is_err());
        assert!(action_from_json(r#"{"type":"tap","x":4294967296,"y":1}"#).is_err());
        assert!(action_from_json(r#"{"type":"wait","ms":-1}"#).is_err());
        assert!(parse_json("1e2").unwrap().as_i64() == Some(100));
    }
    #[test]
    fn visible_text_op_is_redacted() {
        let msg =
            r#"{"op":"visible_text","screen":{"ocr":"code 482916","root":{"text":"Password"}}}"#;
        let out = handle_message(msg).unwrap();
        assert!(!out.contains("482916"));
        assert!(!out.contains("Password"));
    }
}
