use std::{fs, process::Command};

#[test]
fn seeded_widget_failures_keep_input_out_of_diagnostics() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path();
    let dir = app.join("modules/editor");
    fs::create_dir_all(&dir).unwrap();
    fs::write(app.join("app.json"), r#"{"packages":["local/editor"]}"#).unwrap();
    fs::write(
        dir.join("module.contract"),
        "module:\n  view text-editor:\n    prop lines: string[]\n",
    )
    .unwrap();
    let schema = exact_module_schema::local::interface(app, "local/editor").unwrap();
    let mut source = String::from("import AppKit\n");
    super::emit(&schema, "LocalEditor", "Editor", &mut source);
    source.push_str(
        r##"
typealias SceneNativeEvent = ExactNativeAction
@MainActor func exactAppModule(_ tag: String) -> (ExactModule.Type, String)? {
  (EditorModule.self, Editor.tag)
}
final class EditorModule: ExactModule {
  override class var views: [String: ExactNativeFactory] {
    [Editor.tag: Editor.factory { _, events in Editor(events: events) }]
  }
}
struct EditorError: Error, CustomStringConvertible { let description: String }
struct Line: Decodable { let count: Int }
struct Accounts: Decodable {
  enum AccountID: CodingKey {
    case account(Int)
    init?(intValue: Int) { self = .account(intValue) }
    init?(stringValue: String) {
      guard let id = Int(stringValue) else { return nil }
      self = .account(id)
    }
    var intValue: Int? { switch self { case .account(let id): return id } }
    var stringValue: String { String(intValue!) }
  }
  init(from decoder: Decoder) throws {
    let values = try decoder.container(keyedBy: AccountID.self)
    for key in values.allKeys { _ = try values.decode(Line.self, forKey: key) }
  }
}
struct Document: Decodable {
  let byID: Accounts?
  let byName: [String: Line]?
}
final class Editor: LocalEditor_TextEditor {
  let field = NSView()
  override var view: NSView { field }
  override func update(_ props: Props) throws {
    guard let text = props.lines.first else { return }
    if text.hasPrefix("{") {
      _ = try JSONDecoder().decode(Document.self, from: Data(text.utf8))
    }
    throw EditorError(description: text)
  }
  override func destroy() { print("destroy") }
}
@main struct Exercise {
  @MainActor static func main() throws {
    let host = NSView()
    let mount = NativeMount()
    func show(_ json: String) throws {
      try mount.configure(owner: host, parent: host, node: 1, generation: 1,
        payload: "local-s6-editor-text-editor\0" + json) { _, _ in }
      AppModuleHost.owned(by: host).applied(true)
    }
    let bad = #"{"lines":["PRIVATE_INPUT"]}"#
    let accounts = #"{"lines":["{\"byID\":{\"834917259\":{\"count\":false}}}"]}"#
    let numbers = #"{"lines":["{\"byName\":{\"834917259\":{\"count\":false}}}"]}"#
    let names = #"{"lines":["{\"byName\":{\"PRIVATE_KEY\":{\"count\":false}}}"]}"#
    for props in [bad, accounts, numbers, names, #"{"lines":[123456789]}"#, "{}"] {
      mount.teardown()
      for _ in 0..<2 {
        try show(props)
        precondition(mount.instance == nil && host.subviews.count == 1)
        precondition((host.subviews[0] as? NSTextField)?.stringValue == "Native view unavailable")
      }
      try show(#"{"lines":[]}"#)
      precondition(host.subviews.count == 1 && host.subviews.first === mount.instance?.view)
    }
    do {
      try show(bad)
      fatalError("AppKit accepted a failed update")
    } catch let refusal as NativeViewRefusal {
      print(refusal)
    }
    precondition(mount.instance == nil && host.subviews.isEmpty)
  }
}
"##,
    );
    let probe = app.join("Editor.swift");
    fs::write(&probe, source).unwrap();
    for development in [true, false] {
        let bin = app.join("editor");
        let mut build = crate::strings(&[
            "swiftc",
            "-parse-as-library",
            "modules/apple-runtime/ExactAppModules.swift",
            "apple/native-views/NativeProviders.swift",
            "apple/native-views/NativeMount.swift",
            probe.to_str().unwrap(),
            "-o",
            bin.to_str().unwrap(),
        ]);
        if development {
            build.extend(crate::strings(&["-D", "DEVELOPMENT"]));
        } else {
            build.push("-Osize".into());
        }
        crate::run("xcrun", &build).unwrap();
        let run = Command::new(&bin).output().unwrap();
        let log = String::from_utf8_lossy(&run.stderr);
        let out = String::from_utf8_lossy(&run.stdout);
        assert!(run.status.success(), "{out}\n{log}");
        // Each case destroys two failed instances and one recovered instance.
        assert_eq!(out.lines().filter(|s| *s == "destroy").count(), 6 * 3);
        let cause = if development {
            "EditorError"
        } else {
            "PRIVATE_INPUT"
        };
        assert!(
            out.contains(&format!(
                "Cannot update local-s6-editor-text-editor: {cause}"
            )),
            "{out}"
        );
        let diagnostics: Vec<_> = log
            .lines()
            .filter_map(|line| {
                line.split_once("Exact local-s6-editor-text-editor ")
                    .map(|(_, cause)| cause)
            })
            .collect();
        if development {
            assert_eq!(
                diagnostics,
                [
                    "initial update failed with EditorError",
                    "initial update failed with DecodingError.typeMismatch at byID[].count",
                    "initial update failed with DecodingError.typeMismatch at byName[].count",
                    "initial update failed with DecodingError.typeMismatch at byName[].count",
                    "initial update failed with DecodingError.typeMismatch at lines[]",
                    "initial update failed with DecodingError.keyNotFound at lines",
                ]
            );
        } else {
            assert!(!log.contains("text-editor"), "{log}");
        }
        for value in ["PRIVATE_INPUT", "PRIVATE_KEY", "123456789", "834917259"] {
            assert!(!log.contains(value), "{log}");
            if development {
                assert!(!out.contains(value), "{out}");
            }
        }
    }
}
