//! `RowCull.swift`: a vertical list hides its far rows from the render tree only. Each seed
//! must fail the probe with its message (expo/exact#8564).
use super::{acquire_simulator, compile_swift, repo_root, run_on_sim};
use std::fs;

const PROBE: &str = include_str!("RowCullProbe.swift");
const STUBS: &str = include_str!("StyleCornerClip.swift");
const SEEDS: &[(&str, &str, &str, &str)] = &[
    (
        "Style",
        "get { super.isHidden && !culled }",
        "get { super.isHidden }",
        "a culled row left accessibility",
    ),
    (
        "Style",
        "      culled = false\n      super.isHidden = newValue",
        "      super.isHidden = newValue",
        "the scene's hide was lost",
    ),
    (
        "RowCull",
        "guard child.animationKeys() == nil else { continue }",
        "",
        "an animating row was hidden",
    ),
    (
        "RowCull",
        "wasCulled || !(view?.isHidden ?? child.isHidden)",
        "true",
        "a row the scene hid read as shown",
    ),
    (
        "RowCull",
        "if frame.height > band.height, depth < 4 { walk(child, depth + 1) }",
        "",
        "a far row stayed in the render tree",
    ),
    (
        "RowCull",
        "if vertical { walk(scroll.layer, 0) }",
        "walk(scroll.layer, 0)",
        "a list that fits stayed culled",
    ),
    (
        "RowCull",
        "let band = port.insetBy(dx: 0, dy: -margin)",
        "let band = port",
        "the band missed 200 pt",
    ),
    (
        "Style",
        "view.isUserInteractionEnabled && !view.layer.isHidden && view.alpha > 0.01",
        "view.isUserInteractionEnabled && !view.isHidden && view.alpha > 0.01",
        "hit testing walked into a culled row",
    ),
    (
        "RowCull",
        "guard child.animationKeys() == nil else { continue }",
        "guard child.animationKeys() == nil || child.bounds.height > band.height else { continue }",
        "a moving section's rows were culled",
    ),
    (
        "RowCull",
        "if scroll.window == nil { showAll(scroll) } else { scroll.setNeedsLayout() }",
        "scroll.setNeedsLayout()",
        "a list that left the window kept its rows culled",
    ),
    (
        "RowCull",
        "guard !sharing else { return }",
        "",
        "a shared picture lost its culled rows",
    ),
    (
        "RowCull",
        "if wasCulled { setCulled(child, false) }",
        "",
        "a row moved into another list stayed culled",
    ),
];

#[test]
fn row_cull_leaves_only_the_render_tree_with_w1_seeds() {
    let root = repo_root();
    let tmp = tempfile::tempdir().unwrap();
    let read =
        |name: &str| fs::read_to_string(root.join(format!("apple/swift/{name}.swift"))).unwrap();
    let stubs = tmp.path().join("Stubs.swift");
    fs::write(&stubs, STUBS.replacen("@main\n", "", 1)).unwrap();
    let probe = tmp.path().join("Probe.swift");
    fs::write(&probe, PROBE).unwrap();
    let visibility = root.join("apple/development/Visibility.swift");
    let build = |name: &str, style: &str, cull: &str| {
        let (s, c) = (
            tmp.path().join(format!("{name}-Style.swift")),
            tmp.path().join(format!("{name}-RowCull.swift")),
        );
        fs::write(&s, style).unwrap();
        fs::write(&c, cull).unwrap();
        let bin = tmp.path().join(name);
        compile_swift(
            &[&s, &c, &visibility, &stubs, &probe],
            &["BOX_PAINT", "NAV_CHROME", "VIEWPORT", "SCROLL"],
            &bin,
        );
        bin
    };
    let (style, cull) = (read("Style"), read("RowCull"));
    let bin = build("row_cull", &style, &cull);
    let Some(sim) = acquire_simulator() else {
        eprintln!("no simulator runtime; verified compilation only");
        return;
    };
    let out = run_on_sim(&sim, &bin);
    let (stdout, stderr) = (
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr),
    );
    assert!(
        out.status.success() && stdout.contains("ROW_CULL_PASSED"),
        "{stdout}\n{stderr}"
    );
    for (i, (file, anchor, replacement, expected)) in SEEDS.iter().enumerate() {
        let source = if *file == "Style" { &style } else { &cull };
        assert_eq!(
            source.matches(anchor).count(),
            if anchor.starts_with("get") || anchor.starts_with("      culled") {
                2
            } else {
                1
            },
            "missing seed anchor {anchor}"
        );
        let seeded = source.replace(anchor, replacement);
        let (s, c) = if *file == "Style" {
            (seeded.as_str(), cull.as_str())
        } else {
            (style.as_str(), seeded.as_str())
        };
        let out = run_on_sim(&sim, &build(&format!("seed{i}"), s, c));
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            !out.status.success() && stderr.contains(expected),
            "seed {i} ({expected}): {stderr}"
        );
    }
}
