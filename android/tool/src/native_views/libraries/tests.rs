use super::{Libraries, Pin};
use crate::native_views::{
    sdk_tests::{resource_app, run},
    stage_android_native_views,
};

#[test]
fn seeded_shared_maven_pins_name_both_import_chains_on_conflict() {
    let mut graph = Libraries::default();
    let pin = |version: &str, digest: &str| Pin {
        module: "example:Leaf".into(),
        version: version.into(),
        digest: digest.into(),
        via: format!("example:Scan:1 -> example:Leaf:{version}"),
    };
    graph.merge("local/one", pin("1", "a")).unwrap();
    graph.merge("local/two", pin("1", "a")).unwrap();
    assert_eq!(graph.pins.len(), 1);
    for conflicting in [pin("2", "a"), pin("1", "b")] {
        let err = graph.merge("local/two", conflicting).unwrap_err();
        assert!(
            err.contains("local/one -> example:Scan:1 -> example:Leaf:1")
                && err.contains("local/two -> example:Scan:1 -> example:Leaf:"),
            "{err}"
        );
    }
}

// All cases inspect one staging attempt. Only the immutable report survives the temporary app.
fn report() -> &'static str {
    static REPORT: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    REPORT.get_or_init(|| {
        let (tmp, plan) = resource_app();
        let root = tmp.path().join("app");
        let out = tmp.path().join("stage");
        run(&root, "python3", &["-I", "-c", r#"
from pathlib import Path
import json, zipfile

app = Path('app.json')
config = json.loads(app.read_text())
config['android'] = {'permissions': ['android.permission.INTERNET']}
app.write_text(json.dumps(config))

manifest = '''<manifest xmlns:android="http://schemas.android.com/apk/res/android" package="example.map">
    <application><provider/></application>
    <uses-feature android:name="android.hardware.wifi" android:required="false"/>
    <uses-permission android:name="android.permission.INTERNET"/>
    <uses-permission android:name="android.permission.ACCESS_FINE_LOCATION"/>
    <uses-permission android:name="android.permission.ACCESS_COARSE_LOCATION"/>
</manifest>'''
one = Path('modules/one/android')
with zipfile.ZipFile(one/'map.aar', 'w') as z:
    z.writestr('AndroidManifest.xml', manifest)
    for path in ['proguard.txt', 'jni/arm64-v8a/librender.so', 'prefab/modules/render/include/map.hpp',
                 'assets/map.json', 'res/../escape.xml', 'libs/empty.jar']:
        z.writestr(path, 'data')
with zipfile.ZipFile(one/'widgets.aar', 'w') as z:
    z.writestr('AndroidManifest.xml', manifest)
two = Path('modules/two/android')
(two/'broken.aar').write_bytes(b'invalid')
(two/'empty.jar').write_bytes(b'invalid')
with zipfile.ZipFile(two/'invalid.aar', 'w') as z:
    z.writestr('AndroidManifest.xml', '<')
with zipfile.ZipFile(two/'widgets.aar', 'w') as z:
    z.writestr('AndroidManifest.xml', manifest)
    z.writestr('proguard.txt', b'# comment\r\n-keep class bad.\xff')
"#]);
        let report = stage_android_native_views(&plan, &root, &out).unwrap_err();
        assert!(!out.exists());
        report
    })
}

fn expect_issue(path: &str, problem: &str, remedy: &str) {
    assert!(
        report()
            .lines()
            .any(|line| line.contains(path) && line.contains(problem) && line.contains(remedy)),
        "{path} lacks {problem} or {remedy} in {}",
        report()
    );
}

#[test]
fn seeded_aar_bad_jar_and_manifest_do_not_hide_other_entries() {
    for path in [
        "one -> map.aar!/libs/empty.jar",
        "two -> broken.aar",
        "two -> empty.jar",
        "two -> invalid.aar!/AndroidManifest.xml",
    ] {
        expect_issue(&format!("local/{path}:"), "Supply", "valid");
    }
    assert!(!report().contains("Traceback"));
}

#[test]
fn seeded_aar_feature_after_an_unsupported_component() {
    let path = "local/one -> map.aar!/AndroidManifest.xml";
    expect_issue(path, "application", "Use a library");
    expect_issue(path, "uses-feature android.hardware.wifi", "Use a library");
}

fn unsupported_entry(file: &str, remedy: &str) {
    expect_issue(
        &format!("local/one -> map.aar!/{file}:"),
        "unsupported",
        remedy,
    );
}

#[test]
fn seeded_aar_consumer_rules() {
    expect_issue(
        "local/two -> widgets.aar!/proguard.txt:2:",
        "-keep class bad",
        "Encode",
    );
    expect_issue(
        "local/one -> map.aar!/proguard.txt:1:",
        "data",
        "classes.jar",
    );
}

#[test]
fn seeded_aar_native_code() {
    unsupported_entry(
        "jni/arm64-v8a/librender.so",
        "without native shared objects",
    );
}

#[test]
fn seeded_aar_prefab() {
    unsupported_entry(
        "prefab/modules/render/include/map.hpp",
        "without Prefab files",
    );
}

#[test]
fn seeded_aar_resource_path() {
    unsupported_entry("res/../escape.xml", "supported resource paths");
}

#[test]
fn seeded_aar_assets() {
    unsupported_entry("assets/map.json", "without embedded assets");
}

#[test]
fn seeded_aar_permissions_keep_their_sources_across_archives_and_packages() {
    assert!(!report().contains("INTERNET"));
    assert_eq!(
        report().matches("missing approval").count(),
        6,
        "{}",
        report()
    );
    for archive in ["one -> map", "one -> widgets", "two -> widgets"] {
        let path = format!("local/{archive}.aar!/AndroidManifest.xml");
        for name in ["ACCESS_FINE_LOCATION", "ACCESS_COARSE_LOCATION"] {
            expect_issue(&path, name, "app.json android.permissions");
        }
    }
}

fn consumer_app(rules: &str) -> (tempfile::TempDir, exact_plan::Plan) {
    let (tmp, plan) = resource_app();
    run(
        tmp.path(),
        "python3",
        &[
            "-I",
            "-c",
            r#"
from pathlib import Path
import io, struct, sys, zipfile

# A Java 8 class with no fields, methods or attributes.
def library(owner, name, rules):
    jar = io.BytesIO()
    with zipfile.ZipFile(jar, 'w') as z:
        binary = ('vendor/' + name).encode()
        pool = b''.join(struct.pack('>BH', 7, index) +
                        struct.pack('>BH', 1, len(s)) + s
                        for index, s in [(2, binary), (4, b'java/lang/Object')])
        data = struct.pack('>IHHH', 0xcafebabe, 0, 52, 5) + pool + struct.pack('>7H', 33, 1, 3, 0, 0, 0, 0)
        z.writestr('vendor/' + name + '.class', data)
        if 'vendor.Alias' in rules:
            z.writestr('vendor/Alias.class', data)
    with zipfile.ZipFile(Path('app/modules')/owner/'android/lib.aar', 'w') as z:
        z.writestr('proguard.txt', rules)
        z.writestr('AndroidManifest.xml', '<manifest package="vendor"/>')
        z.writestr('classes.jar', jar.getvalue())

library('one', 'One', sys.argv[1])
library('two', 'Two', '-keep class vendor.Two')
"#,
            rules,
        ],
    );
    (tmp, plan)
}

#[test]
fn seeded_consumer_rules_stop_publication_on_any_unparsed_input() {
    let rules = "-keep class vendor.One { *; }
-include other.pro
@other.pro
-dontoptimize
-dontobfuscate
-repackageclasses
-keep class vendor.Two { *; }
-keep class vendor.Alias
-keep class vendor.** { *; }
-keep class vendor.One { *; } -dontshrink
garbage";
    let (tmp, plan) = consumer_app(rules);
    let out = tmp.path().join("out");
    let report = stage_android_native_views(&plan, &tmp.path().join("app"), &out).unwrap_err();
    assert!(!out.exists());
    assert_eq!(
        report.lines().count(),
        rules.lines().count() - 1,
        "{report}"
    );
    for (index, directive) in rules.lines().enumerate().skip(1) {
        let line = index + 1;
        let source = format!("local/one -> lib.aar!/proguard.txt:{line}:");
        assert!(
            report.lines().any(|row| row.starts_with(&source)
                && row.contains(directive)
                && row.contains("classes.jar")),
            "{report}"
        );
    }
}

#[test]
fn seeded_only_selected_consumer_rules_reach_r8() {
    let (tmp, plan) = consumer_app("# omit this\r\n-keep  class vendor.One {\n *; # inline\n}\n");
    let app = tmp.path().join("app");
    let out = tmp.path().join("out");
    stage_android_native_views(&plan, &app, &out).unwrap();
    assert_eq!(
        std::fs::read_to_string(out.join("consumer.pro")).unwrap(),
        "-keep class vendor.One { *; }\n-keep class vendor.Two\n"
    );
    std::fs::write(app.join("app.json"), r#"{"app":{"id":"dev.exact.sdk","name":"SDK"},"packages":["local/one","local/two"],"link":["local/two"]}"#).unwrap();
    let plan = contract::compile_path(&app.join("app.contract")).unwrap();
    let fresh = tmp.path().join("fresh");
    stage_android_native_views(&plan, &app, &fresh).unwrap();
    assert_eq!(
        std::fs::read_to_string(fresh.join("consumer.pro")).unwrap(),
        "-keep class vendor.Two\n"
    );
}

#[test]
#[ignore = "requires Android SDK, JDK and ANDROID_SERIAL for a test emulator"]
fn seeded_consumer_rules_retain_runtime_names_in_release_dex() {
    let (tmp, plan) = resource_app();
    let dir = tmp.path();
    // Exact keeps the host's static entry points. Only the AAR can keep the callee.
    run(
        dir,
        "sh",
        &[
            "-ec",
            r#"
cat > Native.java <<'EOF'
package exact.android;
public class Native {
    public static void main(String[] args) throws Exception {
        System.out.println(Class.forName(args[0]).getMethod(args[1]).invoke(null));
    }
}
EOF
cat > Bridge.java <<'EOF'
package vendor;
public class Bridge {
    public static String ping() { return "pong"; }
}
EOF
javac --release 8 -d . Native.java Bridge.java
jar cf app-classes.jar exact
jar cf classes.jar vendor
echo '<manifest package="vendor.bridge"/>' > AndroidManifest.xml
echo '-keep class vendor.Bridge { *; }' > proguard.txt
zip -q app/modules/one/android/lib.aar AndroidManifest.xml classes.jar proguard.txt
"#,
        ],
    );
    stage_android_native_views(&plan, &dir.join("app"), &dir.join("src")).unwrap();
    let recipe = include_str!("../../../../hybrid/build.sh");
    let recipe = &recipe[recipe.find("compile_dex() {").unwrap()..];
    let function = &recipe[..recipe.find("\n}").unwrap() + 2];
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let probe = [function, r#"
: "${ANDROID_SERIAL:?select a test emulator}"
root=$1
nv_stage=$PWD
stage=$PWD
api_level=29
has_ibc=0
has_hrefs=0
play_input=
android_jar=${EXACT_ANDROID_JAR:-$ANDROID_HOME/platforms/android-36/android.jar}
build_tools=$ANDROID_HOME/build-tools/37.0.0
r8_jar=${R8_JAR:-$ANDROID_HOME/cmdline-tools/latest/lib/r8.jar}
test -f "$r8_jar"
app_java() { java -XX:ActiveProcessorCount=2 "$@"; }
mkdir dex empty
jar cf app-modules.jar -C empty .
kotlin_stdlib="$PWD/stdlib.jar"
jar cf "$kotlin_stdlib" -C empty .
remote=/data/local/tmp/exact-probe-$$.dex
trap 'adb shell rm -f "$remote"' EXIT
for mode in r8 control d8; do
    if [ "$mode" = control ]; then mv src/consumer.pro saved; fi
    if [ "$mode" = d8 ]; then mv saved src/consumer.pro; r8_jar=; fi
    compile_dex > compiler.log || { cat compiler.log >&2; exit 1; }
    adb push dex/classes.dex "$remote"
    adb shell chmod 444 "$remote"
    result=0
    output=$(adb shell dalvikvm -cp "$remote" exact.android.Native vendor.Bridge ping 2>&1) || result=$?
    echo "$mode exit $result $output"
    if [ "$mode" = control ]; then
        test "$result" != 0
        echo "$output" | grep -q ClassNotFoundException
    else
        test "$result" = 0
        echo "$output" | grep -qx pong
    fi
    adb shell rm "$remote"
    rm dex/classes.dex
done
"#].join("\n");
    let output = run(dir, "sh", &["-euc", &probe, "probe", root]);
    println!("{}", String::from_utf8_lossy(&output));
}
