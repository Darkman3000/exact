"""Build the reported deletion and compare the same row with and without a menu."""
from pathlib import Path
import json, sys
import build

here = Path(__file__).resolve().parent
pins = json.loads((here / "pins.json").read_bytes())


menu = (here / "rows.contract").read_text()


def meals(in_visit=True, with_submenu=True):
    """Keep the reported rows. Match the menu to iOS's two rules."""
    start = '          column id="row-menu"'
    end = '        if e.name == "detail":'
    assert menu.count(start) == menu.count(end) == 1
    i, j = menu.index(start), menu.index(end)
    body = menu[i:j]
    if with_submenu:
        body += """            button popovertarget="row-actions":
              text "More"
            column id="row-actions" role="menu" popover="auto" aria-label="More":
              button press=mark popovertarget="row-actions" popovertargetaction="hide":
                text "Count a mark"
"""
    if in_visit:
        body = "".join("  " + line for line in body.splitlines(keepends=True))
    return menu[:i] + body + menu[j:]


def inputs():
    empty = (here / "empty.contract").read_text()
    menu = '          column id="menu"'
    arm = 'contextmenu=aim contextPopover="menu"'
    link = 'link href="/"'
    assert all(empty.count(term) == 1 for term in (menu, arm, link))
    tap = empty[:empty.index(menu)].replace(arm + " ", "").replace(link, "button press=remove")
    assert "contextmenu" not in tap and tap.count("press=remove") == 1
    for name, title, source in [
        ("empty", "List", empty),
        ("rows", "Meals", meals()),
        ("tap", "Tap", tap),
    ]:
        folder = build.TEMP / "inputs" / name
        folder.mkdir(parents=True)
        config = json.loads((build.HELLO / "app.json").read_bytes())
        config["name"] = config["short_name"] = config["app"]["name"] = title
        config["id"] = config["app"]["id"] = "org.example." + name
        build.write(folder / "app.json", config)
        (folder / "app.contract").write_text(source)
        yield folder
    yield build.HELLO


if __name__ == "__main__":
    assert not Path("target").exists()
    build.PINS = pins
    build.inputs = inputs
    build.main(sys.argv[1])
    build.run("git", "merge-base", "--is-ancestor", pins["base"][0], "HEAD")
