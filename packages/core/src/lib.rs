//! Agent core: perceive -> plan -> safety-gate -> act -> verify loop.
//! Platform-independent. Android specifics live behind the `Device` trait,
//! implemented on-device by the Kotlin bridge (Accessibility + Device Owner)
//! and in tests / desktop by ADB or mock devices.

use std::collections::BTreeMap;
use std::fmt;

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    Tap {
        x: i32,
        y: i32,
    },
    LongPress {
        x: i32,
        y: i32,
        ms: u64,
    },
    Swipe {
        x1: i32,
        y1: i32,
        x2: i32,
        y2: i32,
        ms: u64,
    },
    TypeText {
        text: String,
    },
    Key {
        name: String,
    }, // BACK, HOME, ENTER, RECENTS ...
    LaunchApp {
        package: String,
    },
    OpenUrl {
        url: String,
    },
    Call {
        number: String,
    },
    SendSms {
        number: String,
        body: String,
    },
    SetSetting {
        key: String,
        value: String,
    }, // wifi, bluetooth, brightness ...
    InstallApk {
        path: String,
    },
    UninstallApp {
        package: String,
    },
    DeleteFile {
        path: String,
    },
    Wait {
        ms: u64,
    },
    Done {
        summary: String,
    },
    NeedUser {
        reason: String,
    }, // OTP, fingerprint, CAPTCHA, payment confirm
}
impl Action {
    /// Sensitive actions never run silently: they require explicit user approval.
    pub fn sensitivity(&self) -> Sensitivity {
        match self {
            Action::Call { .. } | Action::SendSms { .. } => Sensitivity::Approve,
            Action::UninstallApp { .. } | Action::DeleteFile { .. } | Action::InstallApk { .. } => {
                Sensitivity::Approve
            }
            Action::SetSetting { .. } => Sensitivity::Notify,
            _ => Sensitivity::Auto,
        }
    }
    pub fn is_terminal(&self) -> bool {
        matches!(self, Action::Done { .. } | Action::NeedUser { .. })
    }
    /// Structural sanity checks run before the safety gate: a planner (or a
    /// compromised planner output) must not be able to emit nonsense actions
    /// or shell metacharacters that an ADB transport would interpolate.
    pub fn validate(&self) -> Result<(), String> {
        fn coord(v: i32, name: &str) -> Result<(), String> {
            if (0..=100_000).contains(&v) {
                Ok(())
            } else {
                Err(format!("{name} coordinate out of range: {v}"))
            }
        }
        fn dur(ms: u64) -> Result<(), String> {
            if ms <= 600_000 {
                Ok(())
            } else {
                Err(format!("duration too long: {ms}ms"))
            }
        }
        match self {
            Action::Tap { x, y } => {
                coord(*x, "x")?;
                coord(*y, "y")
            }
            Action::LongPress { x, y, ms } => {
                coord(*x, "x")?;
                coord(*y, "y")?;
                dur(*ms)
            }
            Action::Swipe { x1, y1, x2, y2, ms } => {
                coord(*x1, "x1")?;
                coord(*y1, "y1")?;
                coord(*x2, "x2")?;
                coord(*y2, "y2")?;
                dur(*ms)
            }
            Action::Wait { ms } => dur(*ms),
            Action::TypeText { text } => {
                no_nul(text, "type text")?;
                if text.len() > 10_000 {
                    Err("type text too long".into())
                } else {
                    Ok(())
                }
            }
            Action::Key { name } => {
                if (1..=32).contains(&name.len())
                    && name
                        .chars()
                        .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
                {
                    Ok(())
                } else {
                    Err(format!("bad key name: {name}"))
                }
            }
            Action::LaunchApp { package } | Action::UninstallApp { package } => {
                if valid_package(package) {
                    Ok(())
                } else {
                    Err(format!("bad package name: {package}"))
                }
            }
            Action::OpenUrl { url } => {
                no_nul(url, "url")?;
                if url.len() <= 4096
                    && (url.starts_with("https://") || url.starts_with("http://"))
                    && !url.chars().any(|c| c.is_whitespace() || c.is_control())
                {
                    Ok(())
                } else {
                    Err(format!("url must be http(s) without whitespace: {url}"))
                }
            }
            Action::Call { number } => valid_phone(number),
            Action::SendSms { number, body } => {
                valid_phone(number)?;
                no_nul(body, "sms body")?;
                if body.len() > 2000 {
                    Err("sms body too long".into())
                } else {
                    Ok(())
                }
            }
            Action::SetSetting { key, value } => {
                if !valid_setting_key(key) {
                    return Err(format!("bad setting key: {key}"));
                }
                no_nul(value, "setting value")?;
                if value.len() > 1024 || value.chars().any(|c| c.is_control()) {
                    Err("bad setting value".into())
                } else {
                    Ok(())
                }
            }
            Action::InstallApk { path } => {
                if valid_apk_path(path) {
                    Ok(())
                } else {
                    Err(format!("not an apk path: {path}"))
                }
            }
            Action::DeleteFile { path } => {
                if valid_delete_path(path) {
                    Ok(())
                } else {
                    Err(format!("refusing to delete: {path}"))
                }
            }
            Action::Done { summary } => no_nul(summary, "summary"),
            Action::NeedUser { reason } => no_nul(reason, "reason"),
        }
    }

    /// Short description safe for logs, prompts, and approval text.
    /// Typed secrets, message bodies, and full phone numbers are omitted.
    pub fn audit_summary(&self) -> String {
        match self {
            Action::TypeText { text } => format!("TypeText({} chars)", text.chars().count()),
            Action::SendSms { number, body } => {
                format!(
                    "SendSms(number={}, {} chars)",
                    redact_fragment(number),
                    body.chars().count()
                )
            }
            Action::Call { number } => format!("Call({})", redact_fragment(number)),
            Action::DeleteFile { path } => format!("DeleteFile({path})"),
            Action::InstallApk { path } => format!("InstallApk({path})"),
            Action::OpenUrl { url } => format!("OpenUrl({url})"),
            other => format!("{other:?}"),
        }
    }
}

fn no_nul(s: &str, what: &str) -> Result<(), String> {
    if s.contains('\0') {
        Err(format!("{what} contains a null byte"))
    } else {
        Ok(())
    }
}

/// Android application ids: at least two dot-separated segments, no shell metacharacters.
pub fn valid_package(package: &str) -> bool {
    if package.len() > 255 || !package.contains('.') {
        return false;
    }
    let mut parts = 0usize;
    for part in package.split('.') {
        parts += 1;
        let mut chars = part.chars();
        match chars.next() {
            Some(c) if c.is_ascii_alphabetic() => {}
            _ => return false,
        }
        if !chars.all(|c| c.is_ascii_alphanumeric() || c == '_') {
            return false;
        }
    }
    parts >= 2
}

fn valid_setting_key(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= 128
        && !key.starts_with('.')
        && !key.ends_with('.')
        && !key.contains("..")
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')
}

fn valid_phone(number: &str) -> Result<(), String> {
    let digits = number.chars().filter(|c| c.is_ascii_digit()).count();
    if (1..=15).contains(&digits)
        && number.len() <= 32
        && !number.contains('\0')
        && number
            .chars()
            .all(|c| c.is_ascii_digit() || "+#* ".contains(c))
    {
        Ok(())
    } else {
        Err(format!("bad phone number: {number}"))
    }
}

fn valid_apk_path(path: &str) -> bool {
    path.len() <= 4096
        && path.ends_with(".apk")
        && !path.starts_with('-')
        && !path.chars().any(|c| c.is_control())
        && !path.split(['/', '\\']).any(|p| p == "..")
}

fn valid_delete_path(path: &str) -> bool {
    if path.is_empty() || path.len() > 4096 || path.chars().any(|c| c.is_control()) {
        return false;
    }
    if path.split(['/', '\\']).any(|p| p == "..") {
        return false;
    }
    let trimmed = path.trim_end_matches(['/', '\\']);
    !trimmed.is_empty()
}

/// True when `action` targets a package or setting on a deny list.
pub fn action_blocked(action: &Action, packages: &[String], keys: &[String]) -> bool {
    match action {
        Action::LaunchApp { package } | Action::UninstallApp { package } => {
            packages.iter().any(|p| p == package)
        }
        Action::SetSetting { key, .. } => keys.iter().any(|k| k == key),
        _ => false,
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sensitivity {
    Auto,
    Notify,
    Approve,
}

#[derive(Debug, Clone, Default)]
pub struct UiNode {
    pub text: String,
    pub content_desc: String,
    pub class: String,
    pub package: String,
    pub clickable: bool,
    pub editable: bool,
    pub bounds: (i32, i32, i32, i32),
    pub children: Vec<UiNode>,
}
/// Real Android UI trees are shallow, but perception input is untrusted: cap
/// traversal depth so a pathological tree cannot overflow the stack.
pub const MAX_TREE_DEPTH: usize = 256;
impl UiNode {
    pub fn center(&self) -> (i32, i32) {
        // i64 math: extreme bounds from a malformed tree must not overflow.
        let cx = (self.bounds.0 as i64 + self.bounds.2 as i64) / 2;
        let cy = (self.bounds.1 as i64 + self.bounds.3 as i64) / 2;
        (
            cx.clamp(i32::MIN as i64, i32::MAX as i64) as i32,
            cy.clamp(i32::MIN as i64, i32::MAX as i64) as i32,
        )
    }
    /// Case-insensitive substring search over text and content-description
    /// (planners and users rarely match the screen's exact casing).
    pub fn find_text(&self, needle: &str) -> Option<&UiNode> {
        // An empty needle matches every node (`contains("")`), which would tap
        // whatever happens to be first. Callers must name something.
        if needle.is_empty() {
            return None;
        }
        self.find_text_d(&needle.to_lowercase(), 0)
    }
    fn find_text_d(&self, needle_lc: &str, depth: usize) -> Option<&UiNode> {
        if self.text.to_lowercase().contains(needle_lc)
            || self.content_desc.to_lowercase().contains(needle_lc)
        {
            return Some(self);
        }
        if depth >= MAX_TREE_DEPTH {
            return None;
        }
        self.children
            .iter()
            .find_map(|c| c.find_text_d(needle_lc, depth + 1))
    }
    pub fn flatten_text(&self) -> String {
        let mut out = String::new();
        self.flatten_d(&mut out, 0);
        out
    }
    fn flatten_d(&self, out: &mut String, depth: usize) {
        if !self.text.is_empty() {
            out.push_str(&self.text);
            out.push('\n');
        }
        // Icon-only nodes carry their label in content_desc; without it the
        // planner is blind to most toolbars.
        if !self.content_desc.is_empty() && self.content_desc != self.text {
            out.push_str(&self.content_desc);
            out.push('\n');
        }
        if depth >= MAX_TREE_DEPTH {
            return;
        }
        for c in &self.children {
            c.flatten_d(out, depth + 1);
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct ScreenState {
    pub package: String,
    pub activity: String,
    pub root: Option<UiNode>,
    pub screenshot_png: Option<Vec<u8>>, // from MediaProjection on device
    pub ocr_text: String,
}
impl ScreenState {
    /// Find a UI element by visible text / content-description and return its
    /// tap point. This is the bridge between "tap the Settings icon" and pixels.
    pub fn find_tap_point(&self, needle: &str) -> Option<(i32, i32)> {
        self.root.as_ref()?.find_text(needle).map(|n| n.center())
    }
    pub fn visible_text(&self) -> String {
        let mut s = self
            .root
            .as_ref()
            .map(|r| r.flatten_text())
            .unwrap_or_default();
        if !self.ocr_text.is_empty() {
            if !s.is_empty() && !s.ends_with('\n') {
                s.push('\n');
            }
            s.push_str(&self.ocr_text);
        }
        // Every consumer (MCP, HTTP, LLM prompts, the bridge) leaves the device.
        redact(&s)
    }
}

pub trait Device {
    fn perceive(&mut self) -> Result<ScreenState, String>;
    fn execute(&mut self, action: &Action) -> Result<(), String>;
    fn name(&self) -> &str;
}
pub trait Planner {
    /// Given the goal, history and current screen, decide the next action.
    fn next_action(
        &mut self,
        goal: &str,
        history: &[String],
        screen: &ScreenState,
    ) -> Result<Action, String>;
}
pub trait Approver {
    fn approve(&mut self, action: &Action) -> bool;
    /// Called for `Notify`-sensitivity actions before they run, so the shell
    /// can surface "the agent is about to change a setting" to the user.
    fn notify(&mut self, _action: &Action) {}
    /// Refuse an action without asking. Checked for every non-terminal action,
    /// including Auto and Notify, so a deny list cannot be skipped by sensitivity.
    fn policy_allow(&mut self, _action: &Action) -> bool {
        true
    }
}
pub struct AutoApprover; // tests / trusted mode only
impl Approver for AutoApprover {
    fn approve(&mut self, _a: &Action) -> bool {
        true
    }
}
pub struct DenySensitive;
impl Approver for DenySensitive {
    fn approve(&mut self, a: &Action) -> bool {
        a.sensitivity() != Sensitivity::Approve
    }
}

/// An approver wrapper enforcing per-app / per-setting deny lists on top of
/// any inner approver: blocked targets are refused without asking the user.
pub struct GuardedApprover<A: Approver> {
    pub inner: A,
    pub blocked_packages: Vec<String>,
    pub blocked_setting_keys: Vec<String>,
}
impl<A: Approver> GuardedApprover<A> {
    pub fn new(inner: A) -> Self {
        Self {
            inner,
            blocked_packages: Vec::new(),
            blocked_setting_keys: Vec::new(),
        }
    }
}
impl<A: Approver> Approver for GuardedApprover<A> {
    fn approve(&mut self, a: &Action) -> bool {
        if action_blocked(a, &self.blocked_packages, &self.blocked_setting_keys) {
            return false;
        }
        self.inner.approve(a)
    }
    fn policy_allow(&mut self, a: &Action) -> bool {
        if action_blocked(a, &self.blocked_packages, &self.blocked_setting_keys) {
            return false;
        }
        self.inner.policy_allow(a)
    }
    fn notify(&mut self, a: &Action) {
        self.inner.notify(a);
    }
}

#[derive(Debug, Default, Clone)]
pub struct Memory {
    pub facts: BTreeMap<String, String>,
    pub episodes: Vec<String>,
    /// Learned per-app flows: package -> the action sequence that worked.
    pub flows: BTreeMap<String, Vec<Action>>,
}
impl Memory {
    pub fn remember(&mut self, k: impl Into<String>, v: impl Into<String>) {
        self.facts.insert(k.into(), v.into());
    }
    pub fn log(&mut self, e: impl Into<String>) {
        self.episodes.push(e.into());
        // Long-running agents must not grow the audit log without bound.
        const MAX_EPISODES: usize = 1000;
        if self.episodes.len() > MAX_EPISODES {
            let excess = self.episodes.len() - MAX_EPISODES;
            self.episodes.drain(..excess);
        }
    }
    pub fn learn_flow(&mut self, package: impl Into<String>, steps: Vec<Action>) {
        self.flows.insert(package.into(), steps);
    }
    pub fn flow_for(&self, package: &str) -> Option<&Vec<Action>> {
        self.flows.get(package)
    }
}

/// A scheduled / recurring-task record. The agent's task engine keeps these
/// and runs whatever is due; times are unix seconds supplied by the shell.
#[derive(Debug, Clone, PartialEq)]
pub struct ScheduledTask {
    pub id: String,
    pub goal: String,
    pub due_unix: u64,
    pub repeat_secs: Option<u64>, // None = one-shot
    pub done: bool,
}
#[derive(Debug, Default, Clone)]
pub struct TaskQueue {
    pub tasks: Vec<ScheduledTask>,
}
impl TaskQueue {
    pub fn add(&mut self, t: ScheduledTask) {
        self.tasks.push(t);
    }
    /// Tasks due at or before `now`, not yet done, in due order.
    pub fn due(&self, now: u64) -> Vec<&ScheduledTask> {
        let mut v: Vec<&ScheduledTask> = self
            .tasks
            .iter()
            .filter(|t| !t.done && t.due_unix <= now)
            .collect();
        v.sort_by_key(|t| t.due_unix);
        v
    }
    /// Mark a task run at `now`: one-shots complete; repeating tasks roll
    /// forward to their next slot after `now`.
    pub fn mark_run(&mut self, id: &str, now: u64) {
        if let Some(t) = self.tasks.iter_mut().find(|t| t.id == id) {
            match t.repeat_secs {
                Some(r) if r > 0 && t.due_unix <= now => {
                    // Jump forward in one step. A loop of `+= r` overflows u64
                    // (and hangs) when the gap is large.
                    let elapsed = now - t.due_unix;
                    let steps = elapsed / r + 1;
                    match r
                        .checked_mul(steps)
                        .and_then(|add| t.due_unix.checked_add(add))
                    {
                        Some(next) => t.due_unix = next,
                        None => t.done = true,
                    }
                }
                _ => {
                    t.done = true;
                }
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum RunOutcome {
    Done(String),
    NeedUser(String),
    StepLimit,
    Failed(String),
}

pub struct Agent<D: Device, P: Planner, A: Approver> {
    pub device: D,
    pub planner: P,
    pub approver: A,
    pub memory: Memory,
    pub max_steps: usize,
}
impl<D: Device, P: Planner, A: Approver> Agent<D, P, A> {
    pub fn new(device: D, planner: P, approver: A) -> Self {
        Self {
            device,
            planner,
            approver,
            memory: Memory::default(),
            max_steps: 100,
        }
    }
    pub fn run(&mut self, goal: &str) -> RunOutcome {
        let mut history: Vec<String> = Vec::new();
        for step in 0..self.max_steps {
            let screen = match self.device.perceive() {
                Ok(s) => s,
                Err(e) => return RunOutcome::Failed(e),
            };
            let action = match self.planner.next_action(goal, &history, &screen) {
                Ok(a) => a,
                Err(e) => return RunOutcome::Failed(e),
            };
            match &action {
                Action::Done { summary } => {
                    self.memory.log(format!("step {step}: done: {summary}"));
                    return RunOutcome::Done(summary.clone());
                }
                Action::NeedUser { reason } => {
                    self.memory.log(format!("step {step}: need-user: {reason}"));
                    return RunOutcome::NeedUser(reason.clone());
                }
                _ => {}
            }
            if let Err(e) = action.validate() {
                self.memory.log(format!(
                    "step {step}: INVALID {}: {e}",
                    action.audit_summary()
                ));
                return RunOutcome::Failed(format!("invalid action: {e}"));
            }
            let summary = action.audit_summary();
            // Safety gate runs BEFORE anything is recorded as done or executed.
            // policy_allow covers deny lists for Auto and Notify, not only Approve.
            if !self.approver.policy_allow(&action) {
                self.memory.log(format!(
                    "step {step}: DENIED by policy {summary} on {}",
                    screen.package
                ));
                return RunOutcome::NeedUser(format!("blocked by policy: {summary}"));
            }
            match action.sensitivity() {
                Sensitivity::Approve if !self.approver.approve(&action) => {
                    self.memory.log(format!(
                        "step {step}: DENIED {summary} on {}",
                        screen.package
                    ));
                    return RunOutcome::NeedUser(format!("approval denied for {summary}"));
                }
                Sensitivity::Notify => {
                    self.approver.notify(&action);
                    self.memory.log(format!(
                        "step {step}: NOTIFY {summary} on {}",
                        screen.package
                    ));
                }
                _ => {}
            }
            if let Err(e) = self.device.execute(&action) {
                self.memory
                    .log(format!("step {step}: FAILED {summary}: {e}"));
                return RunOutcome::Failed(e);
            }
            let record = format!("step {step}: {summary} on {}", screen.package);
            history.push(record.clone());
            self.memory.log(record);
        }
        RunOutcome::StepLimit
    }
}
impl fmt::Display for RunOutcome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}

/// A scripted planner: useful for tests, demos and deterministic automations ("flows").
pub struct ScriptedPlanner {
    pub steps: Vec<Action>,
    idx: usize,
}
impl ScriptedPlanner {
    pub fn new(steps: Vec<Action>) -> Self {
        Self { steps, idx: 0 }
    }
}
impl Planner for ScriptedPlanner {
    fn next_action(&mut self, _g: &str, _h: &[String], _s: &ScreenState) -> Result<Action, String> {
        let a = self.steps.get(self.idx).cloned().unwrap_or(Action::Done {
            summary: "script finished".into(),
        });
        self.idx = self.idx.saturating_add(1);
        Ok(a)
    }
}

/// Privacy redaction applied to screen text before it can leave the device
/// (e.g. into an LLM prompt): standalone 4-8 digit codes (OTP/PIN shapes) and
/// anything on a line mentioning a password are masked.
fn sensitive_word(line: &str) -> bool {
    let lower = line.to_lowercase();
    const STEMS: &[&str] = &["password", "passwd", "passcode"];
    if STEMS.iter().any(|w| lower.contains(w)) {
        return true;
    }
    // Short tokens must match a whole word so "hotpot" / "spinning" are kept.
    lower
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|w| matches!(w, "pin" | "otp" | "pwd" | "cvv" | "cvc" | "ssn" | "secret"))
}

fn label_only(line: &str) -> bool {
    let trimmed = line
        .trim()
        .trim_matches(|c: char| !c.is_ascii_alphanumeric())
        .to_lowercase();
    matches!(
        trimmed.as_str(),
        "password"
            | "passwd"
            | "passcode"
            | "pin"
            | "otp"
            | "pwd"
            | "cvv"
            | "cvc"
            | "ssn"
            | "secret"
    )
}

fn flush_digits(cur: &str, digits: usize, out: &mut String) {
    // 4+ covers OTP/PIN shapes and longer secrets (9-digit codes, PANs).
    if digits >= 4 {
        out.push_str("••••");
    } else {
        out.push_str(cur);
    }
}

/// Privacy redaction applied to screen text before it can leave the device
/// (e.g. into an LLM prompt or an MCP tool result): digit runs of 4 or more
/// (OTP, PIN, card numbers) and lines that mention a credential are masked.
/// A line that is only a credential label also masks the following line,
/// which is where Android often puts the field value.
pub fn redact(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut redact_next = false;
    for line in text.lines() {
        if redact_next {
            out.push_str("[redacted line]");
            redact_next = false;
        } else if sensitive_word(line) {
            out.push_str("[redacted line]");
            redact_next = label_only(line);
        } else {
            let mut cur = String::new();
            let mut digits = 0usize;
            for c in line.chars() {
                if c.is_ascii_digit() {
                    digits += 1;
                    cur.push(c);
                } else {
                    flush_digits(&cur, digits, &mut out);
                    cur.clear();
                    digits = 0;
                    out.push(c);
                }
            }
            flush_digits(&cur, digits, &mut out);
        }
        out.push('\n');
    }
    out
}

/// `redact` keeps line structure and always ends with a newline. This trims
/// that for a single label or number.
pub fn redact_fragment(text: &str) -> String {
    redact(text).trim_end_matches('\n').to_string()
}

/// Transport for an LLM planner: the shell (or CLI) owns the actual HTTP
/// call, API key and endpoint; the core only owns prompting + parsing.
pub trait LlmTransport {
    fn complete(&mut self, prompt: &str) -> Result<String, String>;
}

/// An LLM-backed planner. The model is asked for ONE action per step as JSON
/// in the bridge protocol shape; `parse` turns that JSON into an `Action`
/// (the bridge crate's `action_from_json` is the intended implementation, so
/// the core stays dependency-free). Malformed model output fails the run
/// honestly instead of guessing.
pub struct LlmPlanner<T: LlmTransport> {
    pub transport: T,
    pub parse: fn(&str) -> Result<Action, String>,
    pub model_hint: String,
}
impl<T: LlmTransport> LlmPlanner<T> {
    pub fn prompt(goal: &str, history: &[String], screen: &ScreenState) -> String {
        let mut p = String::new();
        p.push_str("You control an Android phone. Reply with exactly one JSON action object and nothing else.\n");
        p.push_str("Action shapes: {\"type\":\"tap\",\"x\":0,\"y\":0}, {\"type\":\"long_press\",\"x\":0,\"y\":0,\"ms\":0}, ");
        p.push_str("{\"type\":\"swipe\",\"x1\":0,\"y1\":0,\"x2\":0,\"y2\":0,\"ms\":0}, {\"type\":\"type_text\",\"text\":\"\"}, ");
        p.push_str("{\"type\":\"key\",\"name\":\"BACK|HOME|RECENTS\"}, {\"type\":\"launch_app\",\"package\":\"\"}, ");
        p.push_str("{\"type\":\"open_url\",\"url\":\"\"}, {\"type\":\"call\",\"number\":\"\"}, ");
        p.push_str("{\"type\":\"send_sms\",\"number\":\"\",\"body\":\"\"}, {\"type\":\"set_setting\",\"key\":\"\",\"value\":\"\"}, ");
        p.push_str("{\"type\":\"wait\",\"ms\":0}, {\"type\":\"done\",\"summary\":\"\"}, {\"type\":\"need_user\",\"reason\":\"\"}.\n");
        p.push_str(&format!("Goal: {goal}\n"));
        if !history.is_empty() {
            p.push_str("History:\n");
            p.push_str(&redact(&history.join("\n")));
        }
        p.push_str(&format!(
            "Current app: {} / {}\n",
            screen.package, screen.activity
        ));
        // visible_text() is already redacted; redact again so a future change
        // to that function cannot leak into a prompt by accident.
        p.push_str(&format!(
            "Visible text:\n{}",
            redact(&screen.visible_text())
        ));
        p
    }
}
impl<T: LlmTransport> Planner for LlmPlanner<T> {
    fn next_action(
        &mut self,
        goal: &str,
        history: &[String],
        screen: &ScreenState,
    ) -> Result<Action, String> {
        let reply = self
            .transport
            .complete(&Self::prompt(goal, history, screen))?;
        let json = extract_json_object(&reply)?;
        (self.parse)(json)
    }
}

/// Pull the first balanced `{...}` out of a model reply. Models wrap JSON in
/// prose; taking the first `{` through the last `}` also swallows a second
/// object or a trailing `}`.
pub fn extract_json_object(reply: &str) -> Result<&str, String> {
    let bytes = reply.as_bytes();
    let start = reply
        .find('{')
        .ok_or_else(|| format!("no JSON object in model reply: {reply}"))?;
    let mut depth = 0i32;
    let mut in_str = false;
    let mut escape = false;
    for (i, &b) in bytes.iter().enumerate().skip(start) {
        if in_str {
            if escape {
                escape = false;
                continue;
            }
            match b {
                b'\\' => escape = true,
                b'"' => in_str = false,
                _ => {}
            }
            continue;
        }
        match b {
            b'"' => in_str = true,
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Ok(&reply[start..=i]);
                }
            }
            _ => {}
        }
    }
    Err(format!("unterminated JSON in model reply: {reply}"))
}

/// Mock device for tests and desktop simulation.
#[derive(Default)]
pub struct MockDevice {
    pub executed: Vec<Action>,
    pub screen: ScreenState,
}
impl Device for MockDevice {
    fn perceive(&mut self) -> Result<ScreenState, String> {
        Ok(self.screen.clone())
    }
    fn execute(&mut self, a: &Action) -> Result<(), String> {
        self.executed.push(a.clone());
        Ok(())
    }
    fn name(&self) -> &str {
        "mock"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn screen_with(text: &str) -> ScreenState {
        ScreenState {
            package: "com.example".into(),
            activity: "Main".into(),
            root: Some(UiNode {
                text: text.into(),
                clickable: true,
                bounds: (0, 0, 200, 100),
                ..Default::default()
            }),
            ..Default::default()
        }
    }
    #[test]
    fn finds_and_taps_text() {
        let s = screen_with("Settings");
        let n = s.root.as_ref().unwrap().find_text("Settings").unwrap();
        assert_eq!(n.center(), (100, 50));
    }
    #[test]
    fn sensitive_actions_need_approval() {
        assert_eq!(
            Action::Call {
                number: "123".into()
            }
            .sensitivity(),
            Sensitivity::Approve
        );
        assert_eq!(Action::Tap { x: 1, y: 2 }.sensitivity(), Sensitivity::Auto);
    }
    #[test]
    fn agent_runs_script_to_done() {
        let dev = MockDevice {
            screen: screen_with("Hi"),
            ..Default::default()
        };
        let plan = ScriptedPlanner::new(vec![
            Action::Tap { x: 10, y: 10 },
            Action::Done {
                summary: "ok".into(),
            },
        ]);
        let mut agent = Agent::new(dev, plan, DenySensitive);
        assert_eq!(agent.run("tap then finish"), RunOutcome::Done("ok".into()));
        assert_eq!(agent.device.executed.len(), 1);
        assert_eq!(agent.memory.episodes.len(), 2);
    }
    #[test]
    fn find_text_is_case_insensitive() {
        let s = screen_with("Settings");
        assert!(s.root.as_ref().unwrap().find_text("settings").is_some());
        assert!(s.root.as_ref().unwrap().find_text("SETTINGS").is_some());
    }
    #[test]
    fn flatten_includes_content_desc() {
        let n = UiNode {
            content_desc: "Back button".into(),
            ..Default::default()
        };
        assert!(n.flatten_text().contains("Back button"));
    }
    #[test]
    fn center_handles_extreme_bounds() {
        let n = UiNode {
            bounds: (i32::MAX - 10, 0, i32::MAX, 10),
            ..Default::default()
        };
        let (cx, _cy) = n.center();
        assert!(cx > i32::MAX - 10);
    }
    #[test]
    fn deep_tree_does_not_overflow() {
        let mut n = UiNode {
            text: "leaf".into(),
            ..Default::default()
        };
        for _ in 0..5000 {
            n = UiNode {
                children: vec![n],
                ..Default::default()
            };
        }
        assert!(n.find_text("leaf").is_none()); // depth-capped, no stack overflow
        assert!(n.flatten_text().len() < 100_000);
    }
    struct RecordingApprover {
        notified: Vec<String>,
    }
    impl Approver for RecordingApprover {
        fn approve(&mut self, _a: &Action) -> bool {
            true
        }
        fn notify(&mut self, a: &Action) {
            self.notified.push(format!("{a:?}"));
        }
    }
    #[test]
    fn notify_actions_are_surfaced() {
        let plan = ScriptedPlanner::new(vec![
            Action::SetSetting {
                key: "wifi".into(),
                value: "on".into(),
            },
            Action::Done {
                summary: "ok".into(),
            },
        ]);
        let mut agent = Agent::new(
            MockDevice::default(),
            plan,
            RecordingApprover { notified: vec![] },
        );
        assert_eq!(agent.run("turn wifi on"), RunOutcome::Done("ok".into()));
        assert_eq!(agent.approver.notified.len(), 1);
        assert!(agent.memory.episodes.iter().any(|e| e.contains("NOTIFY")));
    }
    #[test]
    fn validation_rejects_nonsense() {
        assert!(Action::Tap { x: -5, y: 10 }.validate().is_err());
        assert!(Action::OpenUrl {
            url: "file:///etc/passwd".into()
        }
        .validate()
        .is_err());
        assert!(Action::Call {
            number: "call-me!".into()
        }
        .validate()
        .is_err());
        assert!(Action::Call {
            number: "+880 1234".into()
        }
        .validate()
        .is_ok());
        assert!(Action::DeleteFile { path: "/".into() }.validate().is_err());
        assert!(Action::InstallApk {
            path: "/tmp/x.zip".into()
        }
        .validate()
        .is_err());
    }
    #[test]
    fn find_tap_point_uses_element_center() {
        let s = screen_with("Settings");
        assert_eq!(s.find_tap_point("settings"), Some((100, 50)));
        assert_eq!(s.find_tap_point("missing"), None);
    }
    #[test]
    fn guarded_approver_blocks_listed_packages() {
        let mut g = GuardedApprover::new(AutoApprover);
        g.blocked_packages.push("com.bank.evil".into());
        assert!(!g.approve(&Action::LaunchApp {
            package: "com.bank.evil".into()
        }));
        assert!(g.approve(&Action::LaunchApp {
            package: "com.example.ok".into()
        }));
    }
    #[test]
    fn memory_learns_flows() {
        let mut m = Memory::default();
        m.learn_flow("com.example", vec![Action::Tap { x: 1, y: 2 }]);
        assert_eq!(m.flow_for("com.example").unwrap().len(), 1);
        assert!(m.flow_for("com.other").is_none());
    }
    #[test]
    fn task_queue_due_and_repeat() {
        let mut q = TaskQueue::default();
        q.add(ScheduledTask {
            id: "a".into(),
            goal: "one".into(),
            due_unix: 100,
            repeat_secs: None,
            done: false,
        });
        q.add(ScheduledTask {
            id: "b".into(),
            goal: "hourly".into(),
            due_unix: 50,
            repeat_secs: Some(3600),
            done: false,
        });
        let due = q.due(120);
        assert_eq!(due.len(), 2);
        assert_eq!(due[0].id, "b"); // earliest first
        q.mark_run("a", 120);
        q.mark_run("b", 120);
        assert!(q.due(120).is_empty());
        assert_eq!(q.tasks.iter().find(|t| t.id == "b").unwrap().due_unix, 3650);
        assert_eq!(q.due(3650).len(), 1);
    }
    #[test]
    fn redacts_codes_and_password_lines() {
        let r =
            redact("Your code is 482916 now\nEnter password: hunter2\nTap Settings to continue");
        assert!(!r.contains("482916"));
        assert!(!r.contains("hunter2"));
        assert!(r.contains("Settings"));
        assert_eq!(redact("year 2026 and 12 items"), "year •••• and 12 items\n");
    }
    struct FakeTransport {
        reply: String,
    }
    impl LlmTransport for FakeTransport {
        fn complete(&mut self, _p: &str) -> Result<String, String> {
            Ok(self.reply.clone())
        }
    }
    #[test]
    fn llm_planner_extracts_json_action() {
        let parse = |s: &str| -> Result<Action, String> {
            if s.contains("\"done\"") {
                Ok(Action::Done {
                    summary: "fin".into(),
                })
            } else {
                Err("bad".into())
            }
        };
        let mut p = LlmPlanner {
            transport: FakeTransport {
                reply: "Sure! {\"type\":\"done\",\"summary\":\"fin\"} hope that helps".into(),
            },
            parse,
            model_hint: "test".into(),
        };
        let a = p.next_action("g", &[], &ScreenState::default()).unwrap();
        assert_eq!(
            a,
            Action::Done {
                summary: "fin".into()
            }
        );
        let mut p2 = LlmPlanner {
            transport: FakeTransport {
                reply: "no json here".into(),
            },
            parse,
            model_hint: "test".into(),
        };
        assert!(p2.next_action("g", &[], &ScreenState::default()).is_err());
        let slice =
            extract_json_object(r#"note {"type":"tap","x":1,"y":2} then {"no":1}"#).unwrap();
        assert_eq!(slice, r#"{"type":"tap","x":1,"y":2}"#);
    }
    #[test]
    fn agent_blocks_unapproved_call() {
        let plan = ScriptedPlanner::new(vec![Action::Call {
            number: "999".into(),
        }]);
        let mut agent = Agent::new(MockDevice::default(), plan, DenySensitive);
        match agent.run("call someone") {
            RunOutcome::NeedUser(r) => assert!(r.contains("approval")),
            other => panic!("{other:?}"),
        }
        assert!(agent.device.executed.is_empty());
    }
    #[test]
    fn policy_blocks_auto_launch_and_notify_setting() {
        let mut guard = GuardedApprover::new(AutoApprover);
        guard.blocked_packages.push("com.bank.app".into());
        guard.blocked_setting_keys.push("secure.lock".into());
        let plan = ScriptedPlanner::new(vec![
            Action::LaunchApp {
                package: "com.bank.app".into(),
            },
            Action::Done {
                summary: "nope".into(),
            },
        ]);
        let mut agent = Agent::new(MockDevice::default(), plan, guard);
        match agent.run("open bank") {
            RunOutcome::NeedUser(r) => assert!(r.contains("blocked by policy")),
            other => panic!("{other:?}"),
        }
        assert!(agent.device.executed.is_empty());

        let mut guard = GuardedApprover::new(AutoApprover);
        guard.blocked_setting_keys.push("wifi".into());
        let plan = ScriptedPlanner::new(vec![
            Action::SetSetting {
                key: "wifi".into(),
                value: "1".into(),
            },
            Action::Done {
                summary: "nope".into(),
            },
        ]);
        let mut agent = Agent::new(MockDevice::default(), plan, guard);
        match agent.run("wifi") {
            RunOutcome::NeedUser(r) => assert!(r.contains("blocked by policy")),
            other => panic!("{other:?}"),
        }
        assert!(agent.device.executed.is_empty());
        assert!(agent.memory.episodes.iter().all(|e| !e.contains("NOTIFY")));
    }
    #[test]
    fn failed_execute_is_not_logged_as_done() {
        struct Boom;
        impl Device for Boom {
            fn perceive(&mut self) -> Result<ScreenState, String> {
                Ok(ScreenState::default())
            }
            fn execute(&mut self, _: &Action) -> Result<(), String> {
                Err("nope".into())
            }
            fn name(&self) -> &str {
                "boom"
            }
        }
        let plan = ScriptedPlanner::new(vec![Action::Tap { x: 1, y: 1 }]);
        let mut agent = Agent::new(Boom, plan, AutoApprover);
        assert!(matches!(agent.run("tap"), RunOutcome::Failed(_)));
        assert!(agent.memory.episodes.iter().any(|e| e.contains("FAILED")));
        assert!(agent
            .memory
            .episodes
            .iter()
            .all(|e| !e.starts_with("step 0: Tap")));
    }
    #[test]
    fn validation_rejects_shell_metacharacters() {
        assert!(Action::LaunchApp {
            package: "com.evil;rm".into()
        }
        .validate()
        .is_err());
        assert!(Action::LaunchApp {
            package: "com.ok.app".into()
        }
        .validate()
        .is_ok());
        assert!(Action::SetSetting {
            key: "wifi;reboot".into(),
            value: "1".into()
        }
        .validate()
        .is_err());
        assert!(Action::SetSetting {
            key: "global.wifi_on".into(),
            value: "1".into()
        }
        .validate()
        .is_ok());
        assert!(Action::DeleteFile {
            path: "/sdcard/../etc/passwd".into()
        }
        .validate()
        .is_err());
        assert!(Action::DeleteFile {
            path: "/sdcard/note.txt".into()
        }
        .validate()
        .is_ok());
        assert!(Action::InstallApk {
            path: "-rf.apk".into()
        }
        .validate()
        .is_err());
        assert!(Action::OpenUrl {
            url: "http://example.com/\nreboot".into()
        }
        .validate()
        .is_err());
        assert!(Action::Key {
            name: "back;id".into()
        }
        .validate()
        .is_err());
        assert!(Action::Key {
            name: "BACK".into()
        }
        .validate()
        .is_ok());
        assert!(Action::Call {
            number: "1234567890123456".into()
        }
        .validate()
        .is_err());
    }
    #[test]
    fn redacts_cards_otp_and_following_secret_line() {
        let card = redact("card 4111111111111111 ok");
        assert!(!card.contains("4111"));
        assert!(card.contains("••••"));
        let otp = redact("code 123456789");
        assert!(!otp.contains("123456789"));
        let split = redact("Password\nhunter2\nSettings");
        assert!(!split.contains("hunter2"));
        assert!(split.contains("Settings"));
        assert!(!redact("hotpot recipe").contains("[redacted"));
        assert!(redact("PIN\n1234").contains("[redacted line]"));
    }
    #[test]
    fn empty_needle_matches_nothing() {
        let s = screen_with("Settings");
        assert!(s.find_tap_point("").is_none());
    }
    #[test]
    fn audit_summary_hides_typed_secrets() {
        let a = Action::TypeText {
            text: "hunter2".into(),
        };
        assert!(!a.audit_summary().contains("hunter2"));
        let sms = Action::SendSms {
            number: "5551212".into(),
            body: "secret body".into(),
        };
        let summary = sms.audit_summary();
        assert!(!summary.contains("secret body"));
        assert!(!summary.contains("5551212"));
    }
    #[test]
    fn prompt_redacts_history_and_screen() {
        let screen = ScreenState {
            package: "com.example".into(),
            ocr_text: "otp 482916".into(),
            ..ScreenState::default()
        };
        let prompt = LlmPlanner::<FakeTransport>::prompt(
            "pay",
            &["typed hunter2 and code 998877".into()],
            &screen,
        );
        assert!(!prompt.contains("482916"));
        assert!(!prompt.contains("998877"));
    }
    #[test]
    fn repeat_near_u64_max_does_not_hang() {
        let mut q = TaskQueue::default();
        q.add(ScheduledTask {
            id: "z".into(),
            goal: "g".into(),
            due_unix: u64::MAX - 5,
            repeat_secs: Some(10),
            done: false,
        });
        q.mark_run("z", u64::MAX - 1);
        let t = q.tasks.iter().find(|t| t.id == "z").unwrap();
        assert!(t.done || t.due_unix > u64::MAX - 1);
    }
}
