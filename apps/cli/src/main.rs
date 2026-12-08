use agent_core::*;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(|s| s.as_str()) {
        // Real LLM mode: `agent-cli llm "<goal>"` — drives the MOCK device's
        // fixed demo screen (desktop experimentation). The phone shell swaps
        // in the real device; the planner + safety gate are the real ones.
        Some("llm") => {
            let goal = args.get(2).map(|s| s.as_str()).unwrap_or("open settings");
            llm_demo(goal);
        }
        _ => scripted_demo(),
    }
}

fn scripted_demo() {
    // Demo: deterministic flow on a mock device. Real runs swap MockDevice for
    // the Android bridge device (ADB or on-device JNI) and ScriptedPlanner for an LLM planner.
    let dev = MockDevice {
        screen: ScreenState {
            package: "com.android.settings".into(),
            activity: "Settings".into(),
            ..Default::default()
        },
        ..Default::default()
    };
    let plan = ScriptedPlanner::new(vec![
        Action::LaunchApp {
            package: "com.android.settings".into(),
        },
        Action::Tap { x: 540, y: 800 },
        Action::Done {
            summary: "demo flow complete".into(),
        },
    ]);
    let mut agent = Agent::new(dev, plan, DenySensitive);
    println!("{}", agent.run("open settings and tap"));
}

fn llm_demo(goal: &str) {
    let transport = match agent_android_bridge::CurlTransport::from_env() {
        Ok(t) => t,
        Err(e) => {
            eprintln!("{e} — set SALVER_LLM_API_KEY to use llm mode");
            std::process::exit(2);
        }
    };
    let dev = MockDevice {
        screen: ScreenState {
            package: "com.android.settings".into(),
            activity: "Settings".into(),
            root: Some(UiNode {
                text: "Settings".into(),
                children: vec![
                    UiNode {
                        text: "Wi-Fi".into(),
                        content_desc: "Wi-Fi settings".into(),
                        clickable: true,
                        bounds: (0, 100, 1080, 300),
                        ..Default::default()
                    },
                    UiNode {
                        text: "Bluetooth".into(),
                        clickable: true,
                        bounds: (0, 300, 1080, 500),
                        ..Default::default()
                    },
                ],
                ..Default::default()
            }),
            ..Default::default()
        },
        ..Default::default()
    };
    let planner = LlmPlanner {
        transport,
        parse: agent_android_bridge::action_from_json,
        model_hint: "env".into(),
    };
    let mut agent = Agent::new(dev, planner, DenySensitive);
    agent.max_steps = 8;
    println!("{}", agent.run(goal));
    for e in &agent.memory.episodes {
        println!("  {e}");
    }
}
