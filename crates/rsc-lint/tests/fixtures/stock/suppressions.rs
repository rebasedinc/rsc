// Both native namespaces must compile under stock rustc and Clippy, including before Rust stabilized expect.
#[cfg_attr(any(), expect(sr::empty_else, reason = "Keep both branches visible."))]
pub fn built_in() {}

#[cfg_attr(any(), expect(workspace::handwritten_allow, reason = "Exercise the old policy."))]
pub fn workspace() {}

// The marker must preserve both a Clippy rule and the custom name from this fixture’s configuration.
#[cfg(clippy_control)]
#[cfg_attr(any(), expect(workspace::handwritten_allow, reason = "Exercise the old policy."))]
pub fn control(configuration_probe: i32) -> bool {
    configuration_probe == configuration_probe
}
