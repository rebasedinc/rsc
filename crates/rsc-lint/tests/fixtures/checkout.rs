#[allow(dead_code)]
fn a() {}
#[expect(dead_code)]
fn b() { missing(); }

// #[allow(dead_code)]
const TEXT: &str = "#[expect(dead_code)]";
#[expect(dead_code, reason = r#"fixture"#)]
fn c() {}
macro_rules! m { () => { #[allow(dead_code)] fn inside() {} }; }

#[cfg_attr(any(), expect(workspace::handwritten_allow, reason = "Exercise the old policy."))]
#[allow(dead_code)]
fn d() {}
