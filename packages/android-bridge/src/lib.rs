//! Rust side of the Android bridge. The Kotlin shell (apps/android) loads this
//! as a native library and calls in for planning/safety decisions; this crate
//! calls back out for perception (UI tree / screenshot) and gestures.
//! JNI entry points are added in Phase 2; the pure logic here is testable now.
use agent_core::{Action, Sensitivity};

/// Wire format version between Kotlin shell and Rust core. Bump on breaking change.
pub const BRIDGE_PROTOCOL: u32 = 1;

pub fn classify(action: &Action) -> Sensitivity { action.sensitivity() }
pub fn protocol() -> u32 { BRIDGE_PROTOCOL }

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn protocol_is_v1() { assert_eq!(protocol(), 1); }
    #[test] fn bridge_uses_core_safety() {
        assert_eq!(classify(&Action::DeleteFile{path:"/x".into()}), Sensitivity::Approve);
        assert_eq!(classify(&Action::Tap{x:1,y:1}), Sensitivity::Auto);
    }
}
