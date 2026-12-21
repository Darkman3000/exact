use super::*;

#[test]
#[ignore = "builds Product Tabs and exercises its controls in AppKit offscreen"]
fn selecting_a_product_section_in_appkit() {
    let ws = workspace_root();
    let out = ws.join("target/macos-tab-window");
    let window = ws
        .join("apps/product-tabs")
        .offscreen_window(&out, include_str!("TabWindow.swift"));
    fs::copy(window.home.path().join("tabs.png"), out.join("tabs.png")).unwrap();
}
