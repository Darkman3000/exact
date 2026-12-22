"""Open the signed PressCost apps, including the UIKit controls built by the prior run."""
import json
from visit import HERE, read, tree, unpack_sealed

ID = "org.example.presscost"


def open_build(packages):
    apps = {}
    for name, package in packages.items():
        source = HERE / name
        assert tree(source) == package["sha"], name
        if name == "controls":
            continue
        assert (source / "recipe").read_text().split()[0] == package["pin"]
        assert (source / "product").read_text().split() == package["product"]
        for key, folder in package["bundles"].items():
            apps[key] = unpack_sealed(source / folder, HERE / ("signed-" + key), ID)

    controls = HERE / "controls"
    record = json.loads((controls / "builds.json").read_bytes())
    assert record["tip"] == packages["controls"]["pin"]
    for key in ("eager", "table"):
        apps[key] = app = controls / key / "PressCost.app"
        # Actions restores the bytes. Put back the executable bit.
        (app / "PressCost").chmod(0o755)
    for key in ("eager", "table", "exact"):
        assert tree(apps[key]) == record["apps"][key]["contents"], key
    for app in apps.values():
        read("codesign", "--verify", "--strict", app)
    return apps
