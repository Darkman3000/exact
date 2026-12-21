"""Run each pinned Mac. Keep going if a test fails on one of them."""
import re
import subprocess
import sys
import traceback

import release


identity = "package::process_identity_survives_refresh_windows_and_runtime_replacement"

def observed(arm, tests, code, text):
    names = re.findall(r"^test (\S+) \.\.\. ", text, re.M)
    assert names and (not tests or sorted(names)==sorted(tests)), names
    if code==0:
        assert f"ok. {len(names)} passed; 0 failed; 0 ignored;" in text
        return {"passed":names}
    assert tests==[identity] and code==101, (arm,names,code)
    assert "FAILED. 0 passed; 1 failed; 0 ignored;" in text
    if arm=="stock":
        for name in ["slot", "self"]:
            assert f"error: sending '{name}' risks causing data races" in text
        return {"failed":identity,"at":"Swift would race on both weak references"}
    if arm=="sdk":
        assert "exact-macos refusal: Cannot start the app worker. Check the bundled plan and app data." in text
        assert "No answer from session" in text
        return {"failed":identity,"at":"Worker could not load the files in the test bundle"}
    raise AssertionError((arm,"Unexpected refusal"))

def suite(arm, folder, crate, row, tests):
    code=0
    try:
        release.logged(
            arm, folder, row, release.ROOT,
            "cargo", "test", "--locked", "-p", "exact-macos", "--test", crate, "--",
            "--test-threads=1", "--include-ignored", "--exact", *tests,
        )
    except subprocess.CalledProcessError as e:
        code=e.returncode
    text=(folder/(row+".stdout")).read_text()
    release.record(folder/(row+".observed.json"),observed(arm,tests,code,text))


def fixtures(arm):
    release.git("checkout", "-q", "--detach", release.PINS[arm][0])
    folder = release.OUT / "fixtures" / arm
    folder.mkdir(parents=True)
    windows = [
        "menus::settings_link_opens_and_reuses_its_own_window",
        "menus::links_select_window_support_only_when_the_target_can_open_a_window",
        "menus::accessory_status_window_on_worker",
        "menus::accessory_status_window_on_main",
        "package::seeded_probe_misses_a_close_request_no_open_dialog_receives",
    ]
    if arm in ("dock", "both"):
        windows.append("menus::shelf_keeps_its_last_file_in_the_dock")
    errors = {}
    groups={"workspace":("workspace",[]),
            "windows":("appkit_hardware",windows),
            "identity":("appkit_hardware",[identity])}
    for row,(crate,tests) in groups.items():
        try:
            suite(arm,folder,crate,row,tests)
        except Exception:
            errors[row]=traceback.format_exc()
    return errors


def main(mode):
    run = {"builds": release.main, "fixtures": fixtures}[mode]
    errors = {}
    for arm in release.PINS:
        if mode == "builds" and arm == "sdk":
            continue
        try:
            errors[arm] = run(arm) or {}
        except Exception:
            errors[arm] = {"setup": traceback.format_exc()}
    release.record(release.OUT / (mode + ".json"), errors)
    failed = [arm for arm, result in errors.items() if result]
    if failed:
        raise SystemExit("Failed on " + ", ".join(failed))


if __name__ == "__main__":
    main(sys.argv[1])
