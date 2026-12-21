"""Run both real AppKit provider tests."""
import re
import traceback
from release import OUT, PINS, ROOT, git, logged, record

wanted = ["local_presenter_receives_only_a_pressed_mutation",
          "local_presenter_receives_a_press_from_the_release_list_worker"]
errors = {}
for arm,(rev,_) in PINS.items():
    dest = OUT/"providers"/arm
    dest.mkdir(parents=True)
    try:
        git("checkout","-q","--detach",rev)
        logged(arm,dest,"ibex",ROOT,
               "cargo","test","--locked","-p","exact-macos","--test","ibex",
               "--","--test-threads=1","--include-ignored","--exact",*wanted)
        log = (dest/"ibex.stdout").read_text()
        assert sorted(re.findall(r"^test (\S+) \.\.\. ok$",log,re.M)) == sorted(wanted)
    except Exception:
        errors[arm] = traceback.format_exc()
        print(errors[arm],flush=True)
record(OUT/"providers.json",errors)
assert not errors
