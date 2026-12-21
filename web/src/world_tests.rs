use super::*;

#[test]
fn seeded_world_runtime_hooks_require_exact_anchors() {
    let compiled = contract::compile(
            "type Hud = {\n  coins: number,\n}\ncomponent App:\n  resource hud = exactSurface(\"world\") as shape Hud\n  view:\n    canvas surface=world():\n      text `${hud.coins}`\n",
        )
        .unwrap();
    let manifest = serde_json::json!({ "worlds": { "world": "exact-game-plant-life" } });
    let mut plan = Plan::new(&compiled);
    plan.facts.worlds = Worlds::read(manifest.get("worlds"), &compiled).unwrap();
    assert!(plan.facts.worlds.enabled());
    assert!(!runtime(&plan, false).contains("data-world-cursor"));
    assert!(resource(&plan, &plan.resources[0]));
    let full = crate::mutation::full_transaction();
    assert!(wire(&plan, full.clone()).is_ok());
    let anchor = "addEventListener('pagehide',event=>{if(event.persisted)return;hidden=true;";
    for broken in [String::new(), anchor.repeat(2)] {
        assert!(
            wire(&plan, full.replace(anchor, &broken)).is_err(),
            "{anchor}"
        );
    }
}

#[test]
fn plant_life_builds_on_static_web_with_world_surface() {
    let html = crate::tests::app_index("plant-life");
    assert!(html.contains("data-exact-world=\"world\""), "{html}");
    assert!(
        html.contains("worldExact.surfaceRecord=worldApplyRecord"),
        "{html}"
    );
    assert!(html.contains("worldPost("), "{html}");
    assert!(html.contains("worldMount("), "{html}");
    assert!(html.contains("worldStart();"), "{html}");
    assert!(
        html.contains("<script type=\"module\">") || html.contains("<script>"),
        "{html}"
    );
}

#[test]
fn hello_pays_zero_world_bytes() {
    let html = crate::tests::app_index("hello");
    assert!(!html.contains("worldExact"));
    assert!(!html.contains("data-exact-world"));
    assert!(!html.contains("<script"));
}
