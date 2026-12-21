#!/bin/bash
set -euo pipefail
# Run from the SDK checkout. This test and its inputs live outside it.
kit="$(cd "$(dirname "$0")" && pwd)"
set -C
while IFS=$'\t' read -r name pin path blob; do
    case "$name" in
        product.py|release.py|notes.py|app.ts|screen2.contract|rotation.py) ;;
        *) exit 1 ;;
    esac
    [[ "$pin" =~ ^[a-f0-9]{40}$ && "$blob" =~ ^[a-f0-9]{40}$ ]]
    test "$(git rev-parse "$pin:$path")" = "$blob"
    git cat-file blob "$blob" >"$kit/$name"
done <"$kit/reuse.tsv"
cd "$kit"
git apply --whitespace=error save.patch
shasum -a 256 -c kit.sha256
