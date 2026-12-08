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
impl UiNode {
    pub fn center(&self) -> (i32,i32) { ((self.bounds.0+self.bounds.2)/2, (self.bounds.1+self.bounds.3)/2) }
    pub fn find_text(&self, needle: &str) -> Option<&UiNode> {
        if self.text.contains(needle) || self.content_desc.contains(needle) { return Some(self); }
        self.children.iter().find_map(|c| c.find_text(needle))
    }
    pub fn flatten_text(&self) -> String {
        let mut out = String::new();
        if !self.text.is_empty() { out.push_str(&self.text); out.push('\n'); }
        for c in &self.children { out.push_str(&c.flatten_text()); }
        out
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
pub trait Approver { fn approve(&mut self, action: &Action) -> bool; }
pub struct AutoApprover; // tests / trusted mode only
impl Approver for AutoApprover { fn approve(&mut self, _a: &Action) -> bool { true } }
pub struct DenySensitive;
impl Approver for DenySensitive { fn approve(&mut self, a: &Action) -> bool { a.sensitivity() != Sensitivity::Approve } }

#[derive(Debug, Default, Clone)]
pub struct Memory { pub facts: BTreeMap<String,String>, pub episodes: Vec<String> }
impl Memory {
    pub fn remember(&mut self, k: impl Into<String>, v: impl Into<String>) { self.facts.insert(k.into(), v.into()); }
    pub fn log(&mut self, e: impl Into<String>) { self.episodes.push(e.into()); }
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
            history.push(format!("step {step}: {action:?} on {}", screen.package));
            self.memory.log(history.last().unwrap().clone());
            match &action {
                Action::Done{summary} => return RunOutcome::Done(summary.clone()),
                Action::NeedUser{reason} => return RunOutcome::NeedUser(reason.clone()),
                _ => {}
            }
            if action.sensitivity() == Sensitivity::Approve && !self.approver.approve(&action) {
                return RunOutcome::NeedUser(format!("approval denied for {action:?}"));
            }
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
        self.idx += 1; Ok(a)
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
    #[test] fn agent_blocks_unapproved_call() {
        let plan = ScriptedPlanner::new(vec![Action::Call{number:"999".into()}]);
        let mut agent = Agent::new(MockDevice::default(), plan, DenySensitive);
        match agent.run("call someone") { RunOutcome::NeedUser(r) => assert!(r.contains("approval")), other => panic!("{other:?}") }
        assert!(agent.device.executed.is_empty());
    }
}
