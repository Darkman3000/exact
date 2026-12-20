# Delete the last row

In List, long press “Long press me” and choose Delete. As the menu fades, look for the full message and the Add button. Tap Add and repeat. List uses [the source the reporter posted](https://github.com/expo/exact/issues/6819#issuecomment-7896003365). Tap shows the same empty list after a plain button press. Hello has no menu or list.

In Meals, hold each link. Its whole row should lift. Try a short tap on the red dot to check that its button still works.

The original [Meals source](https://github.com/expo/exact/issues/6819) is in `rows.contract`. iOS requires a link menu with one submenu in the same navigation entry (LLP 1245.000 S4). For this phone test, `last_item.py` moves the menu into that entry and adds More. The rows, styles and actions on them stay the same.

In `pins.json`, “owner” is the maintainer’s work on `b1218/i6819`. “Base” is its version of main. “Trial” is the earlier whole-row patch on that same base.
