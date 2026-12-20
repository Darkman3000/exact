use super::*;

#[test]
fn tier2_hooks_keep_standalone_glyph_text_interactive_and_control_labels_non_interactive() {
    let mut plain = String::new();
    swift_hooks::SwiftHooks::default().emit(&mut plain);
    assert!(
        plain.contains("func isNonInteractiveTextView(_ view: UIView) -> Bool { view is UILabel }")
    );
    assert!(plain.contains("func hasMenuInteraction(_ view: UIView) -> Bool { false }"));
    assert!(
        !plain.contains("UIContextMenuInteraction") && !plain.contains("UIEditMenuInteraction")
    );

    let mut tier2 = String::new();
    swift_hooks::SwiftHooks {
        tier2_text: true,
        ..Default::default()
    }
    .emit(&mut tier2);
    assert!(tier2.contains("if view is UILabel { return true }"));
    assert!(tier2.contains("guard view is GlyphTextView else { return false }"));
    assert!(tier2.contains("if ancestor is UIControl { return true }"));
    assert!(tier2.contains("if ancestor === self { return false }"));
    assert!(
        !tier2.contains("UIContextMenuInteraction") && !tier2.contains("UIEditMenuInteraction")
    );
}

#[test]
fn menu_interaction_predicate_only_scans_when_a_provider_is_selected() {
    let plan = menu_plan("column:", false);
    for tier2 in [false, true] {
        let mut plain = String::new();
        let mut sources = Vec::new();
        let mut hooks = swift_hooks::SwiftHooks {
            tier2_text: tier2,
            ..Default::default()
        };
        let mut no_menus = String::new();
        hooks.select_menus(&mut no_menus, &mut sources, true, false, None, false);
        assert!(sources.is_empty() && !no_menus.contains("settleBarSelection"));
        assert!(no_menus.contains("func bindButtonMenu"));
        hooks.select_menus(&mut plain, &mut sources, false, true, None, false);
        assert!(!plain.contains("BarPop"));
        assert_eq!(
            sources,
            [crate::root().join("apple/swift/ButtonMenu.swift")]
        );
        let mut routed = String::new();
        sources.clear();
        hooks.select_menus(&mut routed, &mut sources, true, true, None, false);
        assert!(routed.contains("BarPop.settle(host, accepted)"));
        assert!(!sources.iter().any(|s| s.ends_with("LinkMenu.swift")));
        assert!(!routed.contains("host.buttonSymbol"));
        for file in ["BarMenu.swift", "BarSelection.swift", "ButtonMenu.swift"] {
            assert!(sources.iter().any(|s| s.ends_with(file)), "{file}");
        }
        hooks.emit(&mut plain);
        assert!(plain.contains("func hasMenuInteraction(_ view: UIView) -> Bool { false }"));
        assert!(
            !plain.contains("UIContextMenuInteraction") && !plain.contains("UIEditMenuInteraction")
        );
        assert!(!plain.contains("view.interactions.contains"));

        let cases: &[(&str, fn(&mut swift_hooks::SwiftHooks, &exact_plan::Plan))] = &[
            ("native_views", |h, _| h.native_views = true),
            ("app_modules", |h, _| h.app_modules = true),
            ("worlds", |h, _| h.worlds = true),
            ("resident", |h, _| h.resident = true),
            ("dynamic_core", |h, p| {
                h.configure_window_hosts(p, false, false, false, false, true);
            }),
            ("context_menus", |h, p| select_link(h, p, false)),
            ("context_menu_symbols", |h, p| select_link(h, p, true)),
        ];
        for (name, enable) in cases {
            let mut out = String::new();
            let mut hooks = swift_hooks::SwiftHooks {
                tier2_text: tier2,
                ..Default::default()
            };
            enable(&mut hooks, &plan);
            hooks.emit(&mut out);
            assert!(
                out.contains("@MainActor func hasMenuInteraction(_ view: UIView) -> Bool { view.interactions.contains { $0 is UIContextMenuInteraction || $0 is UIEditMenuInteraction } }"),
                "{name} (tier2={tier2}):\n{out}"
            );
            let expected = if tier2 {
                "if view is UILabel { return !hasMenuInteraction(view) }"
            } else {
                "func isNonInteractiveTextView(_ view: UIView) -> Bool { view is UILabel && !hasMenuInteraction(view) }"
            };
            assert!(out.contains(expected), "{name} (tier2={tier2}):\n{out}");
        }
    }
}

#[test]
fn filled_button_without_effects_omits_visual_style_and_disabled_styled_selects_it() {
    let plain = contract::compile(
        "component App:\n  view:\n    button buttonStyle=\"filled\":\n      text \"Save\"\n",
    )
    .unwrap();
    let styled_disabled = contract::compile(
        "component App:\n  view:\n    button buttonStyle=\"filled\" disabled=true opacity=1:\n      text \"Save\"\n",
    )
    .unwrap();
    assert!(!crate::selection::visual_effects(&plain));
    assert!(crate::selection::visual_effects(&styled_disabled));
}

fn menu_plan(container: &str, other_list: bool) -> exact_plan::Plan {
    let other = if other_list {
        r#"
      list listStyle="inset-grouped":
        section:
          row:
            text "Other""#
    } else {
        ""
    };
    let indent = "  ".repeat(container.lines().count());
    contract::compile(&format!(
        r#"component App:
  state count = 0
  action aim:
    count = count + 1
  view:
    column:
      {container}
      {indent}link href="/" contextmenu=aim contextPopover="actions":
      {indent}  text "Open"{other}
"#
    ))
    .unwrap()
}

fn select_link(hooks: &mut swift_hooks::SwiftHooks, plan: &exact_plan::Plan, images: bool) {
    let mut out = String::new();
    let mut sources = vec![];
    hooks.images = images;
    hooks.select_menus(&mut out, &mut sources, false, true, Some(plan), false);
    assert!(sources.iter().any(|s| s.ends_with("LinkMenu.swift")));
    assert_eq!(out.contains("host.buttonSymbol"), images);
}

#[test]
fn only_links_in_rows_select_the_row_preview() {
    for (container, other, row) in [
        ("column:", false, false),
        ("column:", true, false),
        ("list:\n        row:", false, true),
        (
            r#"list listStyle="inset-grouped":
        section:
          row:"#,
            false,
            true,
        ),
    ] {
        let plan = menu_plan(container, other);
        for live in [false, true] {
            let mut hooks = swift_hooks::SwiftHooks::default();
            let mut sources = vec![];
            hooks.select_menus(
                &mut String::new(),
                &mut sources,
                false,
                true,
                Some(&plan),
                live,
            );
            assert!(sources.iter().any(|path| path.ends_with("LinkMenu.swift")));
            let selected = sources
                .iter()
                .any(|path| path.ends_with("RowPreview.swift"));
            assert_eq!(selected, row || live, "{container}");
            let dismissal = sources.iter().any(|path| {
                std::fs::read_to_string(path)
                    .unwrap()
                    .contains("dismissalPreviewForItemWithIdentifier")
            });
            assert_eq!(dismissal, selected, "{container}");
        }
    }
}
