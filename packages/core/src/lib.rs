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

#[derive(Debug, Default, Clone)]
pub struct Memory { pub facts: BTreeMap<String,String>, pub episodes: Vec<String> }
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
    #[test] fn agent_blocks_unapproved_call() {
        let plan = ScriptedPlanner::new(vec![Action::Call{number:"999".into()}]);
        let mut agent = Agent::new(MockDevice::default(), plan, DenySensitive);
        match agent.run("call someone") { RunOutcome::NeedUser(r) => assert!(r.contains("approval")), other => panic!("{other:?}") }
        assert!(agent.device.executed.is_empty());
    }
}
