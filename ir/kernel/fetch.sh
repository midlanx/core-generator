#!/bin/bash
# Checks out the latest Linux release in ir/linux, only the files the manifests need (sparse-checkout.sh).
# With COMMIT, that commit instead: CI resolves the latest once and passes it on.
# usage: ir/kernel/fetch.sh [COMMIT]
set -euo pipefail
cd "$(dirname "$0")/../.."
remote=https://github.com/torvalds/linux.git
commit=${1:-}
if [[ -z "$commit" ]]; then
  read -r tag commit <<< "$(ir/kernel/latest.sh "$remote")"
  echo "latest Linux release: $tag"
fi
[[ "$commit" =~ ^[0-9a-f]{40}$ ]] || { echo "error: '$commit' is not a commit" >&2; exit 1; }

# An old submodule checkout has a .git file, not a directory: start over.
[[ -d ir/linux/.git ]] || { rm -rf ir/linux; git init -q ir/linux; git -C ir/linux remote add origin "$remote"; }

retry() {
  local limit=$1; shift
  for attempt in 1 2 3; do
    if timeout "$limit" "$@"; then return 0; fi
    echo "attempt $attempt failed or took over ${limit}s: $*" >&2
    sleep 5
  done
  return 1
}

ir/kernel/sparse-checkout.sh ir/manifest/*.manifest ir/manifest/features/*.manifest |
  git -C ir/linux sparse-checkout set --no-cone --stdin
if [[ "$(git -C ir/linux rev-parse -q --verify HEAD || true)" != "$commit" ]]; then
  retry 300 git -C ir/linux fetch -q --depth 1 --filter=blob:none origin "$commit"
  retry 600 git -C ir/linux checkout -q --detach "$commit"
fi
echo "ir/linux: $commit"
