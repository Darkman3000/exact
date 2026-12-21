"""Run each pinned Mac. Keep going if a test fails on one of them."""
import re
import sys
import traceback

import release


def suite(arm, folder, crate, test=None):
    out = test.replace("::", "_") if test else crate
    release.logged(
        arm, folder, out, release.ROOT,
        "cargo", "test", "--locked", "-p", "exact-macos", "--test", crate, "--",
        "--test-threads=1", "--include-ignored", "--exact", *([test] if test else []),
    )
    log = (folder / (out + ".stdout")).read_text()
    passed = re.findall(r"test (\S+) \.\.\. ", log)
    assert passed and f"ok. {len(passed)} passed; 0 failed; 0 ignored;" in log
    if test:
        assert passed == [test], passed


def fixtures(arm):
    release.git("checkout", "-q", "--detach", release.PINS[arm][0])
    folder = release.OUT / "fixtures" / arm
    folder.mkdir(parents=True)
    windows = [
        "menus::settings_link_opens_and_reuses_its_own_window",
        "menus::links_select_window_support_only_when_the_target_can_open_a_window",
        "menus::accessory_status_window_on_worker",
        "menus::accessory_status_window_on_main",
        "package::process_identity_survives_refresh_windows_and_runtime_replacement",
    ]
    if arm in ("dock", "both"):
        windows.append("menus::shelf_keeps_its_last_file_in_the_dock")
    errors = {}
    for test in [None, *windows]:
        crate = "workspace" if test is None else "appkit_hardware"
        try:
            suite(arm, folder, crate, test)
        except Exception:
            errors[test or crate] = traceback.format_exc()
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
