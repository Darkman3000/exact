//! The delegate pins one generation for all windows, including the embedded fallback.

use super::SelectedPlan;
use exact_apple_tool::swift_sources;

/// Window and build options stay with the executable. Core flags already cover
/// the archive choice behind `styled_measure`. A native store or data actor
/// remains a plan requirement because it decides which provider answers a call.
const BUILD_ONLY: &str = "core.development core.debug_info styled_measure launch workspace \
                          keep_running accessory named_sizes dock_when_open";

/// The final selection's features that a delivered plan can need, and the engine's native
/// tables, which the core link emits only for a build with native hints.
pub(crate) fn host_features(selected: &SelectedPlan, plan: &exact_plan::Plan) -> Vec<String> {
    use exact_core_plan::native_tables::selection_for_native as tables;
    let tables = selected
        .native_hints
        .then(|| tables(plan, selected.scene_admission));
    let bits = (0..8).filter(|bit| tables.unwrap_or(0) & (1 << bit) != 0);
    selected
        .capabilities()
        .into_iter()
        .filter(|name| !BUILD_ONLY.split(' ').any(|flag| flag == *name))
        .map(str::to_owned)
        .chain(bits.map(|bit| format!("tables.{bit}")))
        .collect()
}

/// Adds the final selection to the bundled `delivery.json`.
pub(crate) fn record_host(
    bootstrap: Option<Vec<u8>>,
    selected: &SelectedPlan,
    (plan, bytes): (&exact_plan::Plan, &[u8]),
) -> Result<Option<Vec<u8>>, String> {
    let linked = host_features(selected, plan);
    let names = linked.iter().map(String::as_str);
    let record =
        |json: Vec<u8>| exact_apple_tool::build::delivery::record_mac_host(&json, names, bytes);
    let recorded = bootstrap.map(record).transpose();
    recorded.map_err(|e| format!("record Mac host features: {e:?}"))
}

pub(super) fn emit(swift: &mut String, delivery: bool, ibex: bool, framed: bool) {
    swift.push_str(crate::bundle_plan::reader(delivery || framed));
    swift_sources!(swift; ibex => [r#"
private final class MacIbcSlot {}
private let ibcKey = unsafeBitCast(MacIbcSlot.self, to: UnsafeRawPointer.self)
extension ExactMacAppDelegate {
  var macDeliveryIbc: Data? { objc_getAssociatedObject(self, ibcKey) as? Data }
  func pinBytecode(_ bytes: Data) {
    objc_setAssociatedObject(self, ibcKey, bytes as NSData, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
  }
}
"#]);
    swift.push_str(
        "@MainActor func loadMacLaunchPlan(_ app: ExactMacAppDelegate, embedded: Data) -> Data {\n",
    );
    if delivery {
        swift.push_str(
            r#"  if let host = DeliveryHost.launchBundled() {
    DeliveryHost.attach(host, to: app)
"#,
        );
        swift_sources!(swift; ibex => [r#"    if let pair = DeliveryHost.loadPlanAndAsset(attachedTo: app, planName: "plan.bin", assetName: "app.ibc") {
      app.pinBytecode(pair.asset)
      return host.runsStaged ? pair.plan : embedded
    }
"#] else r#"    if let plan = DeliveryHost.loadPlan(attachedTo: app, name: "plan.bin") {
      return host.runsStaged ? plan : embedded
    }
"#);
        swift.push_str("    DeliveryHost.detach(from: app)\n  }\n");
    }
    swift_sources!(swift; ibex => [r#"  if let url = Bundle.main.url(forResource: "app", withExtension: "ibc"),
    let bytes = try? Data(contentsOf: url, options: .mappedIfSafe) { app.pinBytecode(bytes) }
"#]);
    swift.push_str("  return embedded\n}\n");
    swift_sources!(swift; delivery => [r#"@MainActor func macDeliveryFirstFrame() {
  guard let app = NSApp.delegate as? ExactMacAppDelegate else { return }
  DeliveryHost.attached(to: app)?.notifyFirstPixelAndScheduleHealth()
}
@MainActor func macDeliveryRefused() {
  guard let app = NSApp.delegate as? ExactMacAppDelegate,
    let host = DeliveryHost.attached(to: app) else { return }
  defer { DeliveryHost.detach(from: app) }
  do { try host.markAbnormalExit(nowMs: DispatchTime.now().uptimeNanoseconds / 1_000_000) }
  catch { NSLog("ExactDelivery: %@", error.localizedDescription) }
}
@MainActor func closeMacUpdates(_ app: ExactMacAppDelegate) {
  if let host = DeliveryHost.attached(to: app) {
    do { try host.markCleanExit() }
    catch { NSLog("ExactDelivery: %@", error.localizedDescription) }
    DeliveryHost.detach(from: app)
  }
}
"#] else r#"@inline(__always) func macDeliveryFirstFrame() {}
@inline(__always) func macDeliveryRefused() {}
@inline(__always) func closeMacUpdates(_ app: ExactMacAppDelegate) {}
"#);
}
