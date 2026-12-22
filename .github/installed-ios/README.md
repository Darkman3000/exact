# Update a day card on iOS

Build [today](today) once. On day two the card says **Away** in red. The [next version](tomorrow) says **Today** in blue and takes its top padding from the safe area.

Both apps call `dayCard(count)`. Contract defines the result type and both padding choices. TypeScript chooses the label, color and padding. Compare [today's function](today/app.ts) with [tomorrow's](tomorrow/app.ts). The heading also changes, so you can tell whether the app opened the new plan and bytecode together.

This approach needs the bytecode engine and padding choices in the release you install. It keeps the resource's type and native capabilities the same. If people already have a build that lacks that support, start by shipping a new binary.

## Try a signed update

Use a Mac with Xcode 27.2, the [pinned simulator](../../apple/tool/simulator-pin.json), Python 3.11 or later and the SDK's [Rust and TypeScript tools](../../docs/site/pages/start.md).

From the root of this test branch, give the journey a clean checkout of the SDK it uses.

```sh
kit=$PWD/.github/installed-ios
visit=$(mktemp -d)
git worktree add --detach "$visit/sdk" 8e97e51c57889be376bcaa0cc9b94c3118530c5d
cd "$visit/sdk"
cargo fetch --locked
mkdir "$visit/photos"
python3 "$kit/calendar.py" calendar "$kit" "$visit/photos"
ls "$visit/photos/cards/today"
```

The test creates a disposable signer, serves the staged update on loopback and installs the app on a fresh simulator. Open `launch-1/on-screen.png` for the embedded version and `launch-2/on-screen.png` for the update. Each folder also holds the first frame's text, process ID, feed requests and boot record.

## Check what the sender can tell you

[The red card](red/app.contract) uses literal styles. To run a second test on that release, use its own output folder.

```sh
mkdir "$visit/styles"
python3 "$kit/calendar.py" style "$kit" "$visit/styles"
ls "$visit/styles/cards/red"
```

The CLI runs with the build's own `linked-expressions.json`. It checks the changed condition and two padding values against the embedded plan. The simulator then receives three signed updates in order.

| Offer | What to check |
| --- | --- |
| Rename the card | The first launch of the update says **Home**. |
| Increase the inner padding to 32 points | The text moves down. The release already uses 32 points on its outer column. |
| Change red to blue and **Home** to **Later** | The sender checks the expression bytes. The app rejects the style and shows **Home** on that same launch. |

See `offers/blue/selected.stdout` for the limits of `exact push --check --ios-build` and `launch-6/quarantine.json` for the rejected revision. The test checks every installed file against the original after each launch.
