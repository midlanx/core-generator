#!/bin/bash
# Prints the latest Linux release (vX.Y, no -rc) and its commit: "v7.4 <sha>".
set -euo pipefail
remote=${1:-https://github.com/torvalds/linux.git}
latest=$(git ls-remote --tags "$remote" 'v*' |
  sed -nE 's#^([0-9a-f]{40})\trefs/tags/(v[0-9]+\.[0-9]+)\^\{\}$#\2 \1#p' | sort -V | tail -1)
[[ -n "$latest" ]] || { echo "error: no vX.Y release tag in $remote" >&2; exit 1; }
echo "$latest"
