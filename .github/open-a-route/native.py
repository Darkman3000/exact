"""Film #3648 beside an eager UIKit scroller and a table of reusable cells."""
import json
import plistlib
import re
import shutil

from visit import HERE, logged, read, sha, tree, write

XCRUN = ("xcrun", "-sdk", "iphonesimulator")


def version(word):
    assert re.fullmatch(r"[0-9]+(?:[.][0-9]+){0,2}", word), word
    numbers = list(map(int, word.split(".")))
    return numbers + [0] * (3 - len(numbers))


def build_version(executable):
    lines = read("xcrun", "vtool", "-show-build", executable).splitlines()
    fact = {}
    for key in ["platform", "sdk", "minos"]:
        fact[key], = [v[1] for s in lines if (v := s.split()) and v[0] == key]
    assert fact["platform"] == "IOSSIMULATOR", fact
    return fact


def build(out, original):
    name = "PressCost"
    source = HERE / "Rows.swift"
    shutil.copyfile(source, out / source.name)
    info = original / "Info.plist"
    plist = plistlib.loads(info.read_bytes())
    assert plist["CFBundleExecutable"] == name
    scenes = plist["UIApplicationSceneManifest"]["UISceneConfigurations"]
    scene, = scenes["UIWindowSceneSessionRoleApplication"]
    assert scene["UISceneDelegateClassName"] == name + ".SceneDelegate"

    exact = build_version(original / name)
    assert version(plist["MinimumOSVersion"]) == version(exact["minos"])
    sdk = read(*XCRUN, "--show-sdk-path")
    assert version(read(*XCRUN, "--show-sdk-version")) == version(exact["sdk"])
    triple = "arm64-apple-ios" + exact["minos"] + "-simulator"
    apps = {"exact": original}
    builds = {}
    for case, flags in {"eager": [], "table": ["-D", "TABLE"]}.items():
        app = out / case / original.name
        app.mkdir(parents=True)
        shutil.copyfile(info, app / info.name)
        logged(out / (case + "-compile.log"), *XCRUN, "swiftc", "-parse-as-library",
               "-Osize", "-whole-module-optimization", "-swift-version", "5",
               "-module-name", name, "-sdk", sdk, "-target", triple, *flags,
               source, "-o", app / name, timeout=300)
        builds[case] = build_version(app / name)
        assert builds[case] == exact, builds
        logged(out / (case + "-sign.log"), "codesign", "--force", "-s", "-",
               "--timestamp=none", app, timeout=60)
        read("codesign", "--verify", "--strict", app)
        apps[case] = app

    facts = {
        key: dict(build=exact if key == "exact" else builds[key], contents=tree(app),
                  uuid=read("dwarfdump", "--uuid", app / name))
        for key, app in apps.items()
    }
    write(out / "builds.json", dict(apps=facts, tip=read("git", "rev-parse", "HEAD"),
                                   swift=read(*XCRUN, "swiftc", "--version")))


def open_build(original, expected):
    source = HERE / "controls"
    receipt = source / "builds.json"
    assert sha(receipt) == expected, "wrong build receipt"
    record = json.loads(receipt.read_bytes())
    assert record["tip"] == read("git", "rev-parse", "HEAD")
    assert set(record["apps"]) == {"exact", "eager", "table"}
    apps = {"exact": original}
    for k in ("eager", "table"):
        apps[k] = source / k / original.name
    for k, app in apps.items():
        assert app.resolve(strict=True) == app
        assert tree(app) == record["apps"][k]["contents"], k
    for k in ("eager", "table"):
        # The Actions download preserves bytes and names. Restore the execute bit.
        (apps[k] / "PressCost").chmod(0o755)
        read("codesign", "--verify", "--strict", apps[k])
    return apps
