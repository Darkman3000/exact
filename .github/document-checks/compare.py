"""Exercise each release and its AppKit fixtures on the same Mac."""

import re
import sys
import traceback

import release


def fixtures(arm):
    root = release.ROOT
    folder = release.OUT / "fixtures" / arm
    folder.mkdir(parents=True)
    release.git("checkout", "-q", "--detach", release.PINS[arm][0])
    windows = [
        "menus::settings_link_opens_and_reuses_its_own_window",
        "menus::links_select_window_support_only_when_the_target_can_open_a_window",
        "menus::accessory_status_window_on_worker",
        "menus::accessory_status_window_on_main",
        "package::process_identity_survives_refresh_windows_and_runtime_replacement",
    ]
    if arm in ("dock", "both"):
        windows.append("menus::shelf_keeps_its_last_file_in_the_dock")

    for suite, tests in (("workspace", []), ("appkit_hardware", windows)):
        release.logged(
            arm, folder, suite, root,
            "cargo", "test", "--locked", "-p", "exact-macos", "--test", suite,
            "--", "--test-threads=1", "--include-ignored", "--exact", *tests,
        )
        log = (folder / (suite + ".stdout")).read_text()
        passed = re.findall(r"test (\S+) \.\.\. ", log)
        assert passed and f"ok. {len(passed)} passed; 0 failed; 0 ignored;" in log
        if tests:
            assert sorted(passed) == sorted(tests), (passed, tests)


def main(test):
    run = {"fixtures": fixtures, "builds": release.main}[test]
    errors = {}
    for arm in release.PINS:
        try:
            run(arm)
        except Exception:
            errors[arm] = traceback.format_exc()
    release.record(release.OUT / (test + ".json"), errors)
    if errors:
        raise SystemExit(", ".join(errors))


if __name__ == "__main__":
    main(sys.argv[1])
