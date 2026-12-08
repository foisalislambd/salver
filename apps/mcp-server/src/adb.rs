//! ADB transport: the computer-side `Device` implementation.
//! The phone is reached over USB or Wi-Fi debugging through the standard
//! `adb` binary — no agent app is required on the phone for this mode
//! (the Salver APK adds the standalone on-device mode).
use agent_core::{Action, Device, ScreenState, UiNode};
use std::process::Command;

pub trait AdbRunner {
    fn run(&mut self, args: &[&str]) -> Result<String, String>;
    fn run_binary(&mut self, args: &[&str]) -> Result<Vec<u8>, String> {
        let s = self.run(args)?;
        Ok(s.into_bytes())
    }
}

pub struct RealAdb {
    pub serial: Option<String>,
}
impl AdbRunner for RealAdb {
    fn run(&mut self, args: &[&str]) -> Result<String, String> {
        let out = self.spawn(args)?;
        String::from_utf8(out).map_err(|_| "adb output was not utf-8".to_string())
    }
    fn run_binary(&mut self, args: &[&str]) -> Result<Vec<u8>, String> {
        self.spawn(args)
    }
}
impl RealAdb {
    fn spawn(&mut self, args: &[&str]) -> Result<Vec<u8>, String> {
        let mut full: Vec<&str> = vec!["adb"];
        if let Some(s) = &self.serial {
            full.push("-s");
            full.push(s.as_str());
        }
        full.extend_from_slice(args);
        let out = Command::new(full[0]).args(&full[1..]).output()
            .map_err(|e| format!("failed to run adb (is platform-tools installed?): {e}"))?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            return Err(if err.is_empty() { format!("adb exited with {}", out.status) } else { err });
        }
        Ok(out.stdout)
    }
}

pub struct AdbDevice<R: AdbRunner> {
    pub runner: R,
}
impl<R: AdbRunner> AdbDevice<R> {
    fn shell(&mut self, cmd: &str) -> Result<String, String> {
        self.runner.run(&["shell", cmd])
    }
}

impl<R: AdbRunner> Device for AdbDevice<R> {
    fn name(&self) -> &str { "adb" }

    fn perceive(&mut self) -> Result<ScreenState, String> {
        self.shell("uiautomator dump /sdcard/salver_dump.xml >/dev/null 2>&1")?;
        let xml = self.shell("cat /sdcard/salver_dump.xml")?;
        let root = parse_uiautomator_xml(&xml)?;
        let focus = self.shell("dumpsys window windows 2>/dev/null | grep -E 'mCurrentFocus|mFocusedApp' | head -2")
            .unwrap_or_default();
        let mut package = String::new();
        if let Some(pos) = focus.find('/') {
            let before = &focus[..pos];
            if let Some(sp) = before.rfind(|c: char| c.is_whitespace() || c == '{' || c == '=') {
                package = before[sp + 1..].trim().to_string();
            }
        }
        if package.is_empty() {
            package = root.as_ref().map(|r| r.package.clone()).unwrap_or_default();
        }
        Ok(ScreenState { package, activity: String::new(), root, screenshot_png: None, ocr_text: String::new() })
    }

    fn execute(&mut self, action: &Action) -> Result<(), String> {
        match action {
            Action::Tap { x, y } => { self.shell(&format!("input tap {x} {y}"))?; }
            Action::LongPress { x, y, ms } => { self.shell(&format!("input swipe {x} {y} {x} {y} {ms}"))?; }
            Action::Swipe { x1, y1, x2, y2, ms } => { self.shell(&format!("input swipe {x1} {y1} {x2} {y2} {ms}"))?; }
            Action::TypeText { text } => { self.shell(&format!("input text {}", adb_escape_text(text)))?; }
            Action::Key { name } => {
                let code = match name.as_str() {
                    "BACK" => 4, "HOME" => 3, "ENTER" => 66, "RECENTS" => 187,
                    "POWER" => 26, "VOLUME_UP" => 24, "VOLUME_DOWN" => 25, "MENU" => 82,
                    other => return Err(format!("unknown key: {other}")),
                };
                self.shell(&format!("input keyevent {code}"))?;
            }
            Action::LaunchApp { package } => {
                self.shell(&format!("monkey -p {package} -c android.intent.category.LAUNCHER 1 >/dev/null 2>&1"))?;
            }
            Action::OpenUrl { url } => {
                self.shell(&format!("am start -a android.intent.action.VIEW -d {}", shell_quote(url)))?;
            }
            Action::Call { number } => {
                self.shell(&format!("am start -a android.intent.action.CALL -d tel:{}", number.replace(' ', "")))?;
            }
            Action::SendSms { number, body } => {
                self.shell(&format!(
                    "am start -a android.intent.action.SENDTO -d sms:{} --es sms_body {}",
                    number.replace(' ', ""), shell_quote(body)))?;
            }
            Action::SetSetting { key, value } => {
                // `settings put` namespace is guessed from the key name.
                let ns = if key.starts_with("global.") { "global" }
                    else if key.starts_with("secure.") { "secure" } else { "system" };
                let bare = key.split('.').last().unwrap_or(key);
                self.shell(&format!("settings put {ns} {bare} {}", shell_quote(value)))?;
            }
            Action::InstallApk { path } => { self.runner.run(&["install", "-r", path])?; }
            Action::UninstallApp { package } => { self.runner.run(&["uninstall", package])?; }
            Action::DeleteFile { path } => { self.shell(&format!("rm {}", shell_quote(path)))?; }
            Action::Wait { ms } => { std::thread::sleep(std::time::Duration::from_millis(*ms)); }
            Action::Done { .. } | Action::NeedUser { .. } => {}
        }
        Ok(())
    }
}

/// `adb shell input text` encoding: spaces become %s, shell specials quoted.
pub fn adb_escape_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            ' ' => out.push_str("%s"),
            '"' | '\'' | '\\' | '$' | '`' | '&' | '|' | ';' | '<' | '>' | '(' | ')' => {
                out.push('\\');
                out.push(c);
            }
            '\n' => out.push_str("%s"),
            c => out.push(c),
        }
    }
    out
}

pub fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// Parse uiautomator XML into a UiNode tree.
/// Format: <hierarchy><node text=".." content-desc=".." class=".." package=".."
///   clickable="true" bounds="[x1,y1][x2,y2]"> ...children... </node></hierarchy>
pub fn parse_uiautomator_xml(xml: &str) -> Result<Option<UiNode>, String> {
    let mut stack: Vec<UiNode> = Vec::new();
    let mut root: Option<UiNode> = None;
    let bytes = xml.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'<' {
            if xml[i..].starts_with("</node") {
                let node = stack.pop().ok_or("unbalanced </node>")?;
                if let Some(parent) = stack.last_mut() {
                    parent.children.push(node);
                } else {
                    root = Some(node);
                }
                i = find_gt(xml, i)?;
            } else if xml[i..].starts_with("<node") {
                let end = find_gt(xml, i)?;
                let tag = &xml[i..end];
                let node = node_from_attrs(tag);
                if tag.trim_end_matches('>').trim_end().ends_with('/') {
                    if let Some(parent) = stack.last_mut() {
                        parent.children.push(node);
                    } else {
                        root = Some(node);
                    }
                } else {
                    stack.push(node);
                }
                i = end;
            } else {
                i = find_gt(xml, i)?;
            }
        } else {
            i += 1;
        }
    }
    Ok(root)
}

fn find_gt(xml: &str, from: usize) -> Result<usize, String> {
    xml[from..].find('>').map(|p| from + p + 1).ok_or_else(|| "unterminated tag".to_string())
}

fn attr<'a>(tag: &'a str, name: &str) -> Option<String> {
    let pat = format!("{name}=\"");
    let start = tag.find(&pat)? + pat.len();
    let end = tag[start..].find('"')? + start;
    Some(xml_unescape(&tag[start..end]))
}

fn xml_unescape(s: &str) -> String {
    s.replace("&quot;", "\"").replace("&apos;", "'")
        .replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&")
}

fn node_from_attrs(tag: &str) -> UiNode {
    let bounds = attr(tag, "bounds")
        .and_then(|b| {
            let nums: Vec<i32> = b.split(|c| c == '[' || c == ']' || c == ',')
                .filter(|p| !p.is_empty())
                .filter_map(|p| p.trim().parse().ok())
                .collect();
            if nums.len() == 4 { Some((nums[0], nums[1], nums[2], nums[3])) } else { None }
        })
        .unwrap_or((0, 0, 0, 0));
    UiNode {
        text: attr(tag, "text").unwrap_or_default(),
        content_desc: attr(tag, "content-desc").unwrap_or_default(),
        class: attr(tag, "class").unwrap_or_default(),
        package: attr(tag, "package").unwrap_or_default(),
        clickable: attr(tag, "clickable").as_deref() == Some("true"),
        editable: attr(tag, "class").map(|c| c.contains("EditText")).unwrap_or(false),
        bounds,
        children: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DUMP: &str = r#"<?xml version='1.0' encoding='UTF-8' standalone='yes' ?><hierarchy rotation="0"><node index="0" text="" content-desc="" class="android.widget.FrameLayout" package="com.android.settings" clickable="false" bounds="[0,0][1080,2400]"><node index="1" text="Wi-Fi" content-desc="" class="android.widget.TextView" package="com.android.settings" clickable="true" bounds="[0,100][1080,300]" /></node></hierarchy>"#;

    #[test]
    fn parses_uiautomator_dump() {
        let root = parse_uiautomator_xml(DUMP).unwrap().unwrap();
        assert_eq!(root.package, "com.android.settings");
        let s = ScreenState { root: Some(root), ..Default::default() };
        assert_eq!(s.find_tap_point("wi-fi"), Some((540, 200)));
    }

    #[test]
    fn escapes_text_for_adb() {
        assert_eq!(adb_escape_text("hello world"), "hello%sworld");
        assert_eq!(adb_escape_text("a;b"), "a\\;b");
    }

    #[derive(Default)]
    struct MockRunner { calls: Vec<String> }
    impl AdbRunner for MockRunner {
        fn run(&mut self, args: &[&str]) -> Result<String, String> {
            self.calls.push(args.join(" "));
            if args.iter().any(|a| a.contains("salver_dump")) && args[0] == "shell" && args[1].starts_with("cat") {
                return Ok(DUMP.to_string());
            }
            Ok(String::new())
        }
    }

    #[test]
    fn adb_device_taps_and_perceives() {
        let mut dev = AdbDevice { runner: MockRunner::default() };
        dev.execute(&Action::Tap { x: 10, y: 20 }).unwrap();
        assert!(dev.runner.calls.iter().any(|c| c.contains("input tap 10 20")));
        let screen = dev.perceive().unwrap();
        assert_eq!(screen.find_tap_point("Wi-Fi"), Some((540, 200)));
    }
}
