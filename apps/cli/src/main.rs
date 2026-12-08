use agent_core::*;
use std::io::Write;
use std::process::{Command, Stdio};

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

/// OpenAI-compatible chat-completions transport via curl (no HTTP stack in
/// the binary; the API key never leaves the user's environment config).
/// Env: SALVER_LLM_ENDPOINT (default https://api.openai.com/v1/chat/completions),
///      SALVER_LLM_MODEL (default gpt-4o-mini), SALVER_LLM_API_KEY (required).
struct CurlTransport { endpoint: String, model: String, key: String }
impl LlmTransport for CurlTransport {
    fn complete(&mut self, prompt: &str) -> Result<String, String> {
        let body = format!(
            "{{\"model\":\"{}\",\"messages\":[{{\"role\":\"user\",\"content\":\"{}\"}}],\"temperature\":0}}",
            agent_android_bridge::escape_json(&self.model),
            agent_android_bridge::escape_json(prompt),
        );
        let mut child = Command::new("curl")
            .args(["-sS", "-X", "POST", &self.endpoint,
                   "-H", "Content-Type: application/json",
                   "-H", &format!("Authorization: Bearer {}", self.key),
                   "-d", "@-"])
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped())
            .spawn().map_err(|e| format!("curl spawn failed: {e}"))?;
        child.stdin.take().unwrap().write_all(body.as_bytes()).map_err(|e| e.to_string())?;
        let out = child.wait_with_output().map_err(|e| e.to_string())?;
        if !out.status.success() {
            return Err(format!("llm http failed: {}", String::from_utf8_lossy(&out.stderr)));
        }
        let text = String::from_utf8_lossy(&out.stdout).to_string();
        // Extract choices[0].message.content using the bridge JSON parser.
        let j = agent_android_bridge::parse_json(&text).map_err(|e| format!("llm reply not json: {e}"))?;
        let content = j.get("choices").and_then(|c| c.as_arr()).and_then(|a| a.first())
            .and_then(|c| c.get("message")).and_then(|m| m.get("content"))
            .and_then(|c| c.as_str()).ok_or("llm reply missing choices[0].message.content")?;
        Ok(content.to_string())
    }
}

fn llm_demo(goal: &str) {
    let key = match std::env::var("SALVER_LLM_API_KEY") {
        Ok(k) if !k.is_empty() => k,
        _ => { eprintln!("set SALVER_LLM_API_KEY to use llm mode"); std::process::exit(2); }
    };
    let transport = CurlTransport {
        endpoint: std::env::var("SALVER_LLM_ENDPOINT")
            .unwrap_or_else(|_| "https://api.openai.com/v1/chat/completions".into()),
        model: std::env::var("SALVER_LLM_MODEL").unwrap_or_else(|_| "gpt-4o-mini".into()),
        key,
    };
    let mut dev = MockDevice::default();
    dev.screen = ScreenState {
        package: "com.android.settings".into(), activity: "Settings".into(),
        root: Some(UiNode { text: "Settings".into(), children: vec![
            UiNode { text: "Wi-Fi".into(), content_desc: "Wi-Fi settings".into(), clickable: true, bounds: (0, 100, 1080, 300), ..Default::default() },
            UiNode { text: "Bluetooth".into(), clickable: true, bounds: (0, 300, 1080, 500), ..Default::default() },
        ], ..Default::default() }),
        ..Default::default()
    };
    let planner = LlmPlanner { transport, parse: agent_android_bridge::action_from_json, model_hint: "env".into() };
    let mut agent = Agent::new(dev, planner, DenySensitive);
    agent.max_steps = 8;
    println!("{}", agent.run(goal));
    for e in &agent.memory.episodes { println!("  {e}"); }
}
