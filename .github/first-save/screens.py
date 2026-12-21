"""Start from the published FirstSave screen, including its portrait lock."""
import re
from pathlib import Path

DIR = "save"
CASES = (("press", "glass"), ("press", "plain"), ("press", "filled"), ("menu", "plain"))


def contract(kind, style):
    assert (kind, style) in CASES
    first = Path(__file__).with_name("screen2.contract").read_text()
    assert first.count('buttonStyle="glass"') == 4
    screen = first.replace('buttonStyle="glass"', f'buttonStyle="{style}"')
    if kind == "menu":
        buttons = []

        def opener(match):
            name = match.group(1)
            buttons.append(name)
            return f'testId="{name}" popovertarget="actions-{name}"'

        screen = re.sub(r'testId="([a-z-]+)" press=record', opener, screen)
        assert len(buttons) == len(set(buttons)) == 4
        for name in buttons:
            screen += f'''      column id="actions-{name}" popover="auto" role="menu" aria-label="File actions"
        button testId="choose-{name}" press=record
          text "Save this copy"
'''
    return screen


def test(kind, style):
    assert (kind, style) in CASES

    def save(item):
        press = f'  tap "{item}"\n'
        return press if kind == "press" else press + f'  tap "choose-{item}"\n'

    return ('test "save from both buttons"\n'
            '  expect text "receipt" == "Saved 0"\n'
            + save("first-save")
            + '  expect text "receipt" == "Saved 1"\n'
              '  tap "compare"\n'
            + save("fresh-account")
            + '  expect text "receipt" == "Saved 2"\n')
