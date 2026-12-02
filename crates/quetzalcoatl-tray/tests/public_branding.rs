#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

//! 托盘公开文字统一为 GleanIt；内部 crate、二进制、环境变量与 D-Bus 标识不变。

use quetzalcoatl_tray::model::status_text;

#[test]
fn status_and_platform_surfaces_use_the_public_name() {
    for text in [status_text(true), status_text(false)] {
        assert!(text.contains("GleanIt"), "{text}");
        assert!(!text.contains("Quetzalcoatl"), "{text}");
    }
    for source in [
        include_str!("../src/linux.rs"),
        include_str!("../src/windows.rs"),
        include_str!("../src/main.rs"),
    ] {
        assert!(source.contains("GleanIt"));
        assert!(!source.contains("Quetzalcoatl"));
    }
}
