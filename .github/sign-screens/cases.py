"""Carry the four launch screens across the two Contract grammars."""
import re
from textwrap import indent
from runpy import run_path


def blocks(source):
    lines = source.splitlines()
    depth = lambda s: len(s) - len(s.lstrip())
    for i in range(len(lines) - 1):
        if depth(lines[i+1]) > depth(lines[i]):
            lines[i] += ":"
    return "\n".join(lines) + "\n"


def position(screen):
    old = 'testId="page"'
    assert screen.count(old) == 1
    return screen.replace(old, old + ' position="relative"')


def page_menu(screen):
    # Exact 3 mounts a page menu with its opener. Its item names the menu to close.
    screen = re.sub(r'testId="choose-([a-z-]+)"',
                    r'\g<0> popovertarget="actions-\1" popovertargetaction="hide"', screen)
    start = screen.index('      column id="actions-fresh-account"')
    return screen[:start] + "      if compared:\n" + indent(screen[start:], "  ")


def samples(folder, press):
    save = run_path(str(folder / "screens.py"))
    manifest = (folder / "manifest3.json").read_text()
    for kind, style in save["CASES"]:
        name = f"{kind}-{style}"
        test = blocks(save["test"](kind, style))
        screen = blocks(position(save["contract"](kind, style)))
        yield name, {
            "app.contract": page_menu(screen) if kind == "menu" else screen,
            "app.json": manifest, "app.test.contract": test,
        }
        if name == "press-glass":
            # Keep the root and flex settings from the earlier Exact 3 check.
            yield "glass3", {
                "app.contract": position((folder / "screen3.contract").read_text()),
                "app.json": manifest, "app.test.contract": test,
            }
    yield "seven-routes", {p.name: p.read_text() for p in press.glob("app.*")}
