#!/bin/sh
# Check the current commit on top of main and land it by fast-forward.
set -eu
root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$root"

require_clean() {
  changes=$(git status --porcelain)
  if [ -n "$changes" ]; then
    echo "scripts/land.sh requires a clean working tree" >&2
    exit 1
  fi
}

require_clean
git fetch origin
git rebase origin/main
revision=$(git rev-parse HEAD)
scripts/check.sh
require_clean
if [ "$(git rev-parse HEAD)" != "$revision" ]; then
  echo "HEAD changed while checks ran. Run scripts/land.sh again." >&2
  exit 1
fi
git push origin HEAD:main
