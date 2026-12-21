# Try the reported apps

| Source | What the test builds |
| --- | --- |
| [colin-hunt’s pager](https://github.com/expo/exact/issues/5361) | The 91 days, plus a control that leaves selection stale after a snap. Each release includes its own linker map and build flags. |
| [colin-hunt’s list and revised patch](https://github.com/expo/exact/issues/6819#issuecomment-7896003365) | The list app before and after the patch on the author’s base. A second pair replaces the link with a button that deletes the row with a tap. |

`sources.json` pins the apps and patch, including the space that marks a blank
line of patch context. It also pins the stock and patched Git trees.
`reported.py` checks those trees before and after each build.
