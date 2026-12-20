use super::*;

fn emit(clock: bool, selection: LinkSelection) -> (String, String) {
    let (mut header, mut swift) = (String::new(), String::new());
    CapturedInputs { clock, shown: true }.emit(&mut header, &mut swift, selection);
    (header, swift)
}

fn alias((header, swift): &(String, String), name: &str, symbol: &str) {
    assert!(header.contains(&format!("{symbol}(")), "{symbol}");
    let binding = format!("let exact_session_{name} = {symbol}");
    assert!(swift.lines().any(|line| line == binding), "{binding}");
}

fn drive_links((header, swift): &(String, String)) -> (bool, bool) {
    let alias = "let exact_session_drive = ";
    (
        header.contains("_drive("),
        swift.lines().any(|l| l.starts_with(alias)),
    )
}

#[test]
fn image_take_selects_paired_only_when_reports_selected() {
    for (reports, accessible, suffix) in [
        (false, false, ""),
        (false, true, "_accessible"),
        (true, false, "_paired"),
        (true, true, "_accessible_paired"),
    ] {
        let links = LinkSelection {
            reports,
            companion: true,
            accessible,
            ..Default::default()
        };
        let symbol = format!("exact_images_clock_shown_take{suffix}");
        alias(&emit(true, links), "take", &symbol);
    }
}

#[test]
fn captured_products_select_turn_record_inspection_only_outside_device_release() {
    for clock in [false, true] {
        for companion in [false, true] {
            for (simulator, development) in [(false, false), (true, false), (false, true)] {
                let selected = emit(
                    clock,
                    LinkSelection {
                        native: true,
                        reports: companion,
                        development,
                        inspect: simulator,
                        companion,
                        accessible: companion,
                        ..Default::default()
                    },
                );
                let (header, swift) = &selected;
                assert!(header.contains("_open(") && swift.contains("let exact_session_open = "));
                assert_eq!(header.contains("_deadline("), clock);
                assert_eq!(swift.contains("let exact_images_sizes = "), companion);
                let wanted = simulator || development;
                assert_eq!(swift.contains("let exact_session_keep_turns = "), wanted);
                assert_eq!(
                    drive_links(&selected),
                    (wanted, wanted),
                    "drive declaration and Swift binding: clock={clock}, companion={companion}, simulator={simulator}, development={development}"
                );
            }
        }
    }
}

#[test]
fn canvas_clock_links_do_not_emit_a_turn_record_reader() {
    use super::super::canvas::{self, Configuration};

    for clock in [false, true] {
        let canvas = Configuration {
            clock,
            ..Default::default()
        };
        let mut header = canvas::header();
        let mut swift = String::new();
        canvas.emit_clock(&mut header, &mut swift);
        assert!(header.contains("#define ExactCanvas"));
        assert_eq!(header.contains("exact_canvas_deadline("), clock);
        assert_eq!(swift.contains("let exact_session_deadline = "), clock);
        assert_eq!(drive_links(&(header, swift)), (false, false));
    }
}

#[test]
fn captured_dialog_links_only_sheet_measurement_without_navigation() {
    let plan = |role: &str| {
        contract::compile(&format!(
            r#"component App:
  view:
    dialog id="sample" {role}:
      text "Content"
      button "Close" commandfor="sample" command="close"
"#
        ))
        .unwrap()
    };
    let links = |role: &str| {
        emit(
            true,
            LinkSelection {
                native: true,
                dialog_sheet: crate::selection::dialog_sheet(&plan(role)),
                ..Default::default()
            },
        )
        .1
    };
    let sheet = links("");
    assert!(sheet.contains("exact_session_update_controller ="));
    assert!(sheet.contains("exact_session_update_owner ="));
    assert!(!sheet.contains("exact_session_set_modal_bounds"));
    assert!(!links("role=\"alertdialog\"").contains("exact_session_update_owner"));
}

#[test]
fn captured_navigation_products_link_window_and_in_app_abi_only_when_selected() {
    let links = |navigation, styled| {
        emit(
            true,
            LinkSelection {
                native: true,
                navigation,
                core_in_app: navigation,
                styled,
                ..Default::default()
            },
        )
    };
    let (plain_h, plain_s) = links(false, false);
    assert!(!plain_h.contains("take_window_intent"));
    assert!(!plain_h.contains("update_owner"));
    assert!(!plain_s.contains("exact_session_create_in_app"));

    for styled in [false, true] {
        let bindings = links(true, styled);
        let constructor = if styled {
            "create_styled_in_app"
        } else {
            "create_in_app"
        };
        for name in "target_id set_modal_bounds update_owner update_owner_with_keyboard
        update_controller update_controller_regions update_controller_chain
        next_view_geometry update_view_geometry next_scroll_sample update_scroll_geometry
        scroll_terms scroll_padding scroll_clearance navigation_clearance take_window_intent
        sync_auth_fence export_nav restore_nav"
            .split_ascii_whitespace()
            .chain([constructor])
        {
            alias(&bindings, name, &format!("exact_clock_shown_{name}"));
        }
    }
}

#[test]
fn dialog_products_select_their_constructor_and_acknowledgement_together() {
    let compile = |path| contract::compile_path(&crate::root().join(path)).unwrap();
    let ordinary = compile("apple/tool/tests/navigation_forms/dialog_commands.contract");
    let forms = compile("apps/navigation-forms/app.contract");
    let hello = compile("apps/hello/app.contract");
    assert!(DialogEntries::for_plan(&hello, false, false, false).is_none());
    assert!(DialogEntries::for_plan(&forms, true, false, false).is_none());
    assert!(crate::selection::native(&forms, "Image"));
    assert!(!crate::selection::native(&ordinary, "Image"));
    for (plan, companion, prefix) in [
        (&ordinary, false, "exact_clock_shown_"),
        (&forms, true, "exact_images_clock_shown_"),
    ] {
        let dialogs = DialogEntries::for_plan(plan, false, false, companion)
            .expect("each publication selects its own dialog acknowledgement");
        let mut create = format!("{prefix}create_styled_inputs");
        let mut header = String::new();
        let mut swift = String::new();
        dialogs.emit(&mut create, &mut header, &mut swift);
        assert_eq!(create, format!("{prefix}create_styled_inputs_dialogs"));
        assert!(header.contains(&format!("{prefix}acknowledge_dialogs")));
        assert!(header.contains(&format!("{prefix}set_presented_dialogs")));
        assert_eq!(
            swift,
            format!(
                "let takeDialogCommands = {prefix}acknowledge_dialogs\n\
                     let publishDialogStack = {prefix}set_presented_dialogs\n"
            )
        );
    }
}

#[test]
fn back_guard_products_use_the_ordinary_acknowledgement() {
    let plan = contract::compile(include_str!(
        "../../tests/navigation_forms/guard_only.contract"
    ))
    .unwrap();
    for (companion, prefix) in [
        (false, "exact_clock_shown_"),
        (true, "exact_images_clock_shown_"),
    ] {
        let selected = DialogEntries::for_plan(&plan, false, false, companion).unwrap();
        assert!(selected.guards && !selected.commands);
        for kind in [
            "create",
            "create_styled",
            "create_inputs",
            "create_styled_inputs",
        ] {
            let mut constructor = format!("{prefix}{kind}");
            let mut header = String::new();
            let mut swift = String::new();
            selected.emit(&mut constructor, &mut header, &mut swift);
            assert_eq!(constructor, format!("{prefix}{kind}_back_guards"));
            assert!(header.is_empty() && swift.is_empty());
        }
    }
}

#[test]
fn compile_clock_check_refuses_divergent_flags_and_archives() {
    let flags = crate::strings(&["-D", "CLOCK", "-D", "CAPTURED_CLOCK"]);
    let inputs = Some(CapturedInputs::CLOCK_SHOWN);
    assert!(check_clock(true, inputs, "inputs", &flags).is_ok());
    assert!(check_clock(false, None, "images_shown", &[]).is_ok());
    for result in [
        check_clock(true, inputs, "inputs", &flags[..2]),
        check_clock(true, inputs, "shown", &flags),
        check_clock(false, None, "vectors", &[]),
    ] {
        let error = result.unwrap_err().to_string();
        assert!(
            error.contains("disagree with the plan clock selection"),
            "{error}"
        );
    }
}
