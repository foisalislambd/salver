//! Agent core: perceive -> plan -> safety-gate -> act -> verify loop.
//! Platform-independent. Android specifics live behind the `Device` trait,
//! implemented on-device by the Kotlin bridge (Accessibility + Device Owner)
//! and in tests / desktop by ADB or mock devices.

use std::collections::BTreeMap;
use std::fmt;

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    Tap { x: i32, y: i32 },
    LongPress { x: i32, y: i32, ms: u64 },
    Swipe { x1: i32, y1: i32, x2: i32, y2: i32, ms: u64 },
    TypeText { text: String },
    Key { name: String },               // BACK, HOME, ENTER, RECENTS ...
    LaunchApp { package: String },
    OpenUrl { url: String },
    Call { number: String },
    SendSms { number: String, body: String },
    SetSetting { key: String, value: String }, // wifi, bluetooth, brightness ...
    InstallApk { path: String },
    UninstallApp { package: String },
    DeleteFile { path: String },
    Wait { ms: u64 },
    Done { summary: String },
    NeedUser { reason: String },        // OTP, fingerprint, CAPTCHA, payment confirm
}
impl Action {
    /// Sensitive actions never run silently: they require explicit user approval.
    pub fn sensitivity(&self) -> Sensitivity {
        match self {
            Action::Call{..} | Action::SendSms{..} => Sensitivity::Approve,
            Action::UninstallApp{..} | Action::DeleteFile{..} | Action::InstallApk{..} => Sensitivity::Approve,
            Action::SetSetting{..} => Sensitivity::Notify,
            _ => Sensitivity::Auto,
        }
    }
    pub fn is_terminal(&self) -> bool { matches!(self, Action::Done{..} | Action::NeedUser{..}) }
    /// Structural sanity checks run before the safety gate: a planner (or a
    /// compromised planner output) must not be able to emit nonsense actions.
    pub fn validate(&self) -> Result<(), String> {
        fn coord(v: i32, name: &str) -> Result<(), String> {
            if (0..=100_000).contains(&v) { Ok(()) } else { Err(format!("{name} coordinate out of range: {v}")) }
        }
        fn dur(ms: u64) -> Result<(), String> {
            if ms <= 600_000 { Ok(()) } else { Err(format!("duration too long: {ms}ms")) }
        }
        match self {
            Action::Tap{x, y} => { coord(*x, "x")?; coord(*y, "y") }
            Action::LongPress{x, y, ms} => { coord(*x, "x")?; coord(*y, "y")?; dur(*ms) }
            Action::Swipe{x1, y1, x2, y2, ms} => { coord(*x1, "x1")?; coord(*y1, "y1")?; coord(*x2, "x2")?; coord(*y2, "y2")?; dur(*ms) }
            Action::Wait{ms} => dur(*ms),
            Action::TypeText{text} => if text.len() > 10_000 { Err("type text too long".into()) } else { Ok(()) },
            Action::Key{name} => if name.is_empty() { Err("empty key name".into()) } else { Ok(()) },
            Action::LaunchApp{package} | Action::UninstallApp{package} =>
                if package.is_empty() || !package.contains('.') { Err(format!("bad package name: {package}")) } else { Ok(()) },
            Action::OpenUrl{url} => if url.starts_with("https://") || url.starts_with("http://") { Ok(()) } else { Err(format!("url must be http(s): {url}")) },
            Action::Call{number} | Action::SendSms{number, ..} =>
                if number.chars().all(|c| c.is_ascii_digit() || "+#* ".contains(c)) && number.chars().any(|c| c.is_ascii_digit()) { Ok(()) } else { Err(format!("bad phone number: {number}")) },
            Action::SetSetting{key, ..} => if key.is_empty() { Err("empty setting key".into()) } else { Ok(()) },
            Action::InstallApk{path} => if path.ends_with(".apk") { Ok(()) } else { Err(format!("not an apk path: {path}")) },
            Action::DeleteFile{path} => if path.is_empty() || path == "/" { Err(format!("refusing to delete: {path}")) } else { Ok(()) },
            Action::Done{..} | Action::NeedUser{..} => Ok(()),
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sensitivity { Auto, Notify, Approve }

#[derive(Debug, Clone, Default)]
pub struct UiNode {
    pub text: String, pub content_desc: String, pub class: String,
    pub package: String, pub clickable: bool, pub editable: bool,
    pub bounds: (i32,i32,i32,i32), pub children: Vec<UiNode>,
}
/// Real Android UI trees are shallow, but perception input is untrusted: cap
/// traversal depth so a pathological tree cannot overflow the stack.
pub const MAX_TREE_DEPTH: usize = 256;
impl UiNode {
    pub fn center(&self) -> (i32,i32) {
        // i64 math: extreme bounds from a malformed tree must not overflow.
        let cx = (self.bounds.0 as i64 + self.bounds.2 as i64) / 2;
        let cy = (self.bounds.1 as i64 + self.bounds.3 as i64) / 2;
        (cx.clamp(i32::MIN as i64, i32::MAX as i64) as i32,
         cy.clamp(i32::MIN as i64, i32::MAX as i64) as i32)
    }
    /// Case-insensitive substring search over text and content-description
    /// (planners and users rarely match the screen's exact casing).
    pub fn find_text(&self, needle: &str) -> Option<&UiNode> { self.find_text_d(needle, 0) }
    fn find_text_d(&self, needle: &str, depth: usize) -> Option<&UiNode> {
        let n = needle.to_lowercase();
        if self.text.to_lowercase().contains(&n) || self.content_desc.to_lowercase().contains(&n) { return Some(self); }
        if depth >= MAX_TREE_DEPTH { return None; }
        self.children.iter().find_map(|c| c.find_text_d(needle, depth + 1))
    }
    pub fn flatten_text(&self) -> String { let mut out = String::new(); self.flatten_d(&mut out, 0); out }
    fn flatten_d(&self, out: &mut String, depth: usize) {
        if !self.text.is_empty() { out.push_str(&self.text); out.push('\n'); }
        // Icon-only nodes carry their label in content_desc; without it the
        // planner is blind to most toolbars.
        if !self.content_desc.is_empty() && self.content_desc != self.text { out.push_str(&self.content_desc); out.push('\n'); }
        if depth >= MAX_TREE_DEPTH { return; }
        for c in &self.children { c.flatten_d(out, depth + 1); }
    }
}

#[derive(Debug, Clone, Default)]
pub struct ScreenState {
    pub package: String, pub activity: String,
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
        let mut s = self.root.as_ref().map(|r| r.flatten_text()).unwrap_or_default();
        if !self.ocr_text.is_empty() { s.push_str(&self.ocr_text); }
        s
    }
}

pub trait Device {
    fn perceive(&mut self) -> Result<ScreenState, String>;
    fn execute(&mut self, action: &Action) -> Result<(), String>;
    fn name(&self) -> &str;
}
pub trait Planner {
    /// Given the goal, history and current screen, decide the next action.
    fn next_action(&mut self, goal: &str, history: &[String], screen: &ScreenState) -> Result<Action, String>;
}
pub trait Approver {
    fn approve(&mut self, action: &Action) -> bool;
    /// Called for `Notify`-sensitivity actions before they run, so the shell
    /// can surface "the agent is about to change a setting" to the user.
    fn notify(&mut self, _action: &Action) {}
}
pub struct AutoApprover; // tests / trusted mode only
impl Approver for AutoApprover { fn approve(&mut self, _a: &Action) -> bool { true } }
pub struct DenySensitive;
impl Approver for DenySensitive { fn approve(&mut self, a: &Action) -> bool { a.sensitivity() != Sensitivity::Approve } }

/// An approver wrapper enforcing per-app / per-setting deny lists on top of
/// any inner approver: blocked targets are refused without asking the user.
pub struct GuardedApprover<A: Approver> {
    pub inner: A,
    pub blocked_packages: Vec<String>,
    pub blocked_setting_keys: Vec<String>,
}
impl<A: Approver> GuardedApprover<A> {
    pub fn new(inner: A) -> Self { Self{inner, blocked_packages: Vec::new(), blocked_setting_keys: Vec::new()} }
}
impl<A: Approver> Approver for GuardedApprover<A> {
    fn approve(&mut self, a: &Action) -> bool {
        match a {
            Action::LaunchApp{package} | Action::UninstallApp{package}
                if self.blocked_packages.iter().any(|p| p == package) => return false,
            Action::SetSetting{key, ..}
                if self.blocked_setting_keys.iter().any(|k| k == key) => return false,
            _ => {}
        }
        self.inner.approve(a)
    }
    fn notify(&mut self, a: &Action) { self.inner.notify(a); }
}

#[derive(Debug, Default, Clone)]
pub struct Memory {
    pub facts: BTreeMap<String,String>,
    pub episodes: Vec<String>,
    /// Learned per-app flows: package -> the action sequence that worked.
    pub flows: BTreeMap<String, Vec<Action>>,
}
impl Memory {
    pub fn remember(&mut self, k: impl Into<String>, v: impl Into<String>) { self.facts.insert(k.into(), v.into()); }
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
    pub fn flow_for(&self, package: &str) -> Option<&Vec<Action>> { self.flows.get(package) }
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
pub struct TaskQueue { pub tasks: Vec<ScheduledTask> }
impl TaskQueue {
    pub fn add(&mut self, t: ScheduledTask) { self.tasks.push(t); }
    /// Tasks due at or before `now`, not yet done, in due order.
    pub fn due(&self, now: u64) -> Vec<&ScheduledTask> {
        let mut v: Vec<&ScheduledTask> = self.tasks.iter().filter(|t| !t.done && t.due_unix <= now).collect();
        v.sort_by_key(|t| t.due_unix);
        v
    }
    /// Mark a task run at `now`: one-shots complete; repeating tasks roll
    /// forward to their next slot after `now`.
    pub fn mark_run(&mut self, id: &str, now: u64) {
        if let Some(t) = self.tasks.iter_mut().find(|t| t.id == id) {
            match t.repeat_secs {
                Some(r) if r > 0 => { while t.due_unix <= now { t.due_unix += r; } }
                _ => { t.done = true; let _ = now; }
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum RunOutcome { Done(String), NeedUser(String), StepLimit, Failed(String) }

pub struct Agent<D: Device, P: Planner, A: Approver> {
    pub device: D, pub planner: P, pub approver: A,
    pub memory: Memory, pub max_steps: usize,
}
impl<D: Device, P: Planner, A: Approver> Agent<D,P,A> {
    pub fn new(device: D, planner: P, approver: A) -> Self { Self{device, planner, approver, memory: Memory::default(), max_steps: 100} }
    pub fn run(&mut self, goal: &str) -> RunOutcome {
        let mut history: Vec<String> = Vec::new();
        for step in 0..self.max_steps {
            let screen = match self.device.perceive() { Ok(s)=>s, Err(e)=>return RunOutcome::Failed(e) };
            let action = match self.planner.next_action(goal, &history, &screen) { Ok(a)=>a, Err(e)=>return RunOutcome::Failed(e) };
            match &action {
                Action::Done{summary} => { self.memory.log(format!("step {step}: done: {summary}")); return RunOutcome::Done(summary.clone()); }
                Action::NeedUser{reason} => { self.memory.log(format!("step {step}: need-user: {reason}")); return RunOutcome::NeedUser(reason.clone()); }
                _ => {}
            }
            if let Err(e) = action.validate() {
                self.memory.log(format!("step {step}: INVALID {action:?}: {e}"));
                return RunOutcome::Failed(format!("invalid action: {e}"));
            }
            // Safety gate runs BEFORE anything is recorded as done or executed.
            match action.sensitivity() {
                Sensitivity::Approve if !self.approver.approve(&action) => {
                    self.memory.log(format!("step {step}: DENIED {action:?} on {}", screen.package));
                    return RunOutcome::NeedUser(format!("approval denied for {action:?}"));
                }
                Sensitivity::Notify => {
                    self.approver.notify(&action);
                    self.memory.log(format!("step {step}: NOTIFY {action:?} on {}", screen.package));
                }
                _ => {}
            }
            history.push(format!("step {step}: {action:?} on {}", screen.package));
            self.memory.log(history.last().unwrap().clone());
            if let Err(e) = self.device.execute(&action) { return RunOutcome::Failed(e); }
        }
        RunOutcome::StepLimit
    }
}
impl fmt::Display for RunOutcome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { write!(f, "{self:?}") }
}

/// A scripted planner: useful for tests, demos and deterministic automations ("flows").
pub struct ScriptedPlanner { pub steps: Vec<Action>, idx: usize }
impl ScriptedPlanner { pub fn new(steps: Vec<Action>) -> Self { Self{steps, idx:0} } }
impl Planner for ScriptedPlanner {
    fn next_action(&mut self, _g: &str, _h: &[String], _s: &ScreenState) -> Result<Action, String> {
        let a = self.steps.get(self.idx).cloned().unwrap_or(Action::Done{summary:"script finished".into()});
        self.idx = self.idx.saturating_add(1); Ok(a)
    }
}

/// Privacy redaction applied to screen text before it can leave the device
/// (e.g. into an LLM prompt): standalone 4-8 digit codes (OTP/PIN shapes) and
/// anything on a line mentioning a password are masked.
pub fn redact(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for line in text.lines() {
        if line.to_lowercase().contains("password") || line.to_lowercase().contains("passwd") {
            out.push_str("[redacted line]");
        } else {
            let mut cur = String::new();
            let mut digits = 0usize;
            for c in line.chars() {
                if c.is_ascii_digit() { digits += 1; cur.push(c); }
                else {
                    if (4..=8).contains(&digits) { out.push_str("••••"); } else { out.push_str(&cur); }
                    cur.clear(); digits = 0; out.push(c);
                }
            }
            if (4..=8).contains(&digits) { out.push_str("••••"); } else { out.push_str(&cur); }
        }
        out.push('\n');
    }
    out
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
        if !history.is_empty() { p.push_str(&format!("History:\n{}\n", history.join("\n"))); }
        p.push_str(&format!("Current app: {} / {}\n", screen.package, screen.activity));
        p.push_str(&format!("Visible text:\n{}", redact(&screen.visible_text())));
        p
    }
}
impl<T: LlmTransport> Planner for LlmPlanner<T> {
    fn next_action(&mut self, goal: &str, history: &[String], screen: &ScreenState) -> Result<Action, String> {
        let reply = self.transport.complete(&Self::prompt(goal, history, screen))?;
        // Models love to wrap JSON in prose/fences; extract the object.
        let start = reply.find('{').ok_or_else(|| format!("no JSON object in model reply: {reply}"))?;
        let end = reply.rfind('}').ok_or_else(|| format!("unterminated JSON in model reply: {reply}"))?;
        (self.parse)(&reply[start..=end])
    }
}

/// Mock device for tests and desktop simulation.
#[derive(Default)]
pub struct MockDevice { pub executed: Vec<Action>, pub screen: ScreenState }
impl Device for MockDevice {
    fn perceive(&mut self) -> Result<ScreenState, String> { Ok(self.screen.clone()) }
    fn execute(&mut self, a: &Action) -> Result<(), String> { self.executed.push(a.clone()); Ok(()) }
    fn name(&self) -> &str { "mock" }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn screen_with(text: &str) -> ScreenState {
        ScreenState{ package:"com.example".into(), activity:"Main".into(),
            root: Some(UiNode{ text: text.into(), clickable:true, bounds:(0,0,200,100), ..Default::default() }),
            ..Default::default() }
    }
    #[test] fn finds_and_taps_text() {
        let s = screen_with("Settings");
        let n = s.root.as_ref().unwrap().find_text("Settings").unwrap();
        assert_eq!(n.center(), (100,50));
    }
    #[test] fn sensitive_actions_need_approval() {
        assert_eq!(Action::Call{number:"123".into()}.sensitivity(), Sensitivity::Approve);
        assert_eq!(Action::Tap{x:1,y:2}.sensitivity(), Sensitivity::Auto);
    }
    #[test] fn agent_runs_script_to_done() {
        let mut dev = MockDevice::default(); dev.screen = screen_with("Hi");
        let plan = ScriptedPlanner::new(vec![Action::Tap{x:10,y:10}, Action::Done{summary:"ok".into()}]);
        let mut agent = Agent::new(dev, plan, DenySensitive);
        assert_eq!(agent.run("tap then finish"), RunOutcome::Done("ok".into()));
        assert_eq!(agent.device.executed.len(), 1);
        assert_eq!(agent.memory.episodes.len(), 2);
    }
    #[test] fn find_text_is_case_insensitive() {
        let s = screen_with("Settings");
        assert!(s.root.as_ref().unwrap().find_text("settings").is_some());
        assert!(s.root.as_ref().unwrap().find_text("SETTINGS").is_some());
    }
    #[test] fn flatten_includes_content_desc() {
        let n = UiNode{ content_desc: "Back button".into(), ..Default::default() };
        assert!(n.flatten_text().contains("Back button"));
    }
    #[test] fn center_handles_extreme_bounds() {
        let n = UiNode{ bounds: (i32::MAX - 10, 0, i32::MAX, 10), ..Default::default() };
        let (cx, _cy) = n.center();
        assert!(cx > i32::MAX - 10);
    }
    #[test] fn deep_tree_does_not_overflow() {
        let mut n = UiNode{ text: "leaf".into(), ..Default::default() };
        for _ in 0..5000 { n = UiNode{ children: vec![n], ..Default::default() }; }
        assert!(n.find_text("leaf").is_none()); // depth-capped, no stack overflow
        assert!(n.flatten_text().len() < 100_000);
    }
    struct RecordingApprover { notified: Vec<String> }
    impl Approver for RecordingApprover {
        fn approve(&mut self, _a: &Action) -> bool { true }
        fn notify(&mut self, a: &Action) { self.notified.push(format!("{a:?}")); }
    }
    #[test] fn notify_actions_are_surfaced() {
        let plan = ScriptedPlanner::new(vec![
            Action::SetSetting{key:"wifi".into(), value:"on".into()},
            Action::Done{summary:"ok".into()},
        ]);
        let mut agent = Agent::new(MockDevice::default(), plan, RecordingApprover{notified: vec![]});
        assert_eq!(agent.run("turn wifi on"), RunOutcome::Done("ok".into()));
        assert_eq!(agent.approver.notified.len(), 1);
        assert!(agent.memory.episodes.iter().any(|e| e.contains("NOTIFY")));
    }
    #[test] fn validation_rejects_nonsense() {
        assert!(Action::Tap{x:-5, y:10}.validate().is_err());
        assert!(Action::OpenUrl{url:"file:///etc/passwd".into()}.validate().is_err());
        assert!(Action::Call{number:"call-me!".into()}.validate().is_err());
        assert!(Action::Call{number:"+880 1234".into()}.validate().is_ok());
        assert!(Action::DeleteFile{path:"/".into()}.validate().is_err());
        assert!(Action::InstallApk{path:"/tmp/x.zip".into()}.validate().is_err());
    }
    #[test] fn find_tap_point_uses_element_center() {
        let s = screen_with("Settings");
        assert_eq!(s.find_tap_point("settings"), Some((100, 50)));
        assert_eq!(s.find_tap_point("missing"), None);
    }
    #[test] fn guarded_approver_blocks_listed_packages() {
        let mut g = GuardedApprover::new(AutoApprover);
        g.blocked_packages.push("com.bank.evil".into());
        assert!(!g.approve(&Action::LaunchApp{package:"com.bank.evil".into()}));
        assert!(g.approve(&Action::LaunchApp{package:"com.example.ok".into()}));
    }
    #[test] fn memory_learns_flows() {
        let mut m = Memory::default();
        m.learn_flow("com.example", vec![Action::Tap{x:1, y:2}]);
        assert_eq!(m.flow_for("com.example").unwrap().len(), 1);
        assert!(m.flow_for("com.other").is_none());
    }
    #[test] fn task_queue_due_and_repeat() {
        let mut q = TaskQueue::default();
        q.add(ScheduledTask{id:"a".into(), goal:"one".into(), due_unix:100, repeat_secs:None, done:false});
        q.add(ScheduledTask{id:"b".into(), goal:"hourly".into(), due_unix:50, repeat_secs:Some(3600), done:false});
        let due = q.due(120);
        assert_eq!(due.len(), 2);
        assert_eq!(due[0].id, "b"); // earliest first
        q.mark_run("a", 120);
        q.mark_run("b", 120);
        assert!(q.due(120).is_empty());
        assert_eq!(q.tasks.iter().find(|t| t.id == "b").unwrap().due_unix, 3650);
        assert_eq!(q.due(3650).len(), 1);
    }
    #[test] fn redacts_codes_and_password_lines() {
        let r = redact("Your code is 482916 now\nEnter password: hunter2\nTap Settings to continue");
        assert!(!r.contains("482916"));
        assert!(!r.contains("hunter2"));
        assert!(r.contains("Settings"));
        assert_eq!(redact("year 2026 and 12 items"), "year •••• and 12 items\n");
    }
    struct FakeTransport { reply: String }
    impl LlmTransport for FakeTransport { fn complete(&mut self, _p: &str) -> Result<String, String> { Ok(self.reply.clone()) } }
    #[test] fn llm_planner_extracts_json_action() {
        let parse = |s: &str| -> Result<Action, String> {
            if s.contains("\"done\"") { Ok(Action::Done{summary:"fin".into()}) } else { Err("bad".into()) }
        };
        let mut p = LlmPlanner{ transport: FakeTransport{reply:"Sure! {\"type\":\"done\",\"summary\":\"fin\"} hope that helps".into()}, parse, model_hint:"test".into() };
        let a = p.next_action("g", &[], &ScreenState::default()).unwrap();
        assert_eq!(a, Action::Done{summary:"fin".into()});
        let mut p2 = LlmPlanner{ transport: FakeTransport{reply:"no json here".into()}, parse, model_hint:"test".into() };
        assert!(p2.next_action("g", &[], &ScreenState::default()).is_err());
    }
    #[test] fn agent_blocks_unapproved_call() {
        let plan = ScriptedPlanner::new(vec![Action::Call{number:"999".into()}]);
        let mut agent = Agent::new(MockDevice::default(), plan, DenySensitive);
        match agent.run("call someone") { RunOutcome::NeedUser(r) => assert!(r.contains("approval")), other => panic!("{other:?}") }
        assert!(agent.device.executed.is_empty());
    }
}
