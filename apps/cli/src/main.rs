use agent_core::*;
fn main() {
    // Demo: deterministic flow on a mock device. Real runs swap MockDevice for
    // the Android bridge device (ADB or on-device JNI) and ScriptedPlanner for an LLM planner.
    let mut dev = MockDevice::default();
    dev.screen = ScreenState { package: "com.android.settings".into(), activity: "Settings".into(), ..Default::default() };
    let plan = ScriptedPlanner::new(vec![
        Action::LaunchApp { package: "com.android.settings".into() },
        Action::Tap { x: 540, y: 800 },
        Action::Done { summary: "demo flow complete".into() },
    ]);
    let mut agent = Agent::new(dev, plan, DenySensitive);
    println!("{}", agent.run("open settings and tap"));
}
