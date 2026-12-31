#!/usr/bin/env bash
# Brings the commits of this clone to main, also while others push: takes what is new there, checks, pushes, and
# starts again if somebody was faster. What was checked once only needs a short check then, see check.py.
set -uo pipefail
cd "$(dirname "$0")/.." || exit 1

if [ -n "$(git status --porcelain)" ]; then
  echo "Commit, stash or ignore these first:"
  git status --short
  exit 1
fi
for _ in 1 2 3 4 5 6 7 8 9 10; do
  git fetch -q origin main || exit 1
  git rebase -q origin/main || {
    echo "Solve the conflict and finish the rebase, or give up with git rebase --abort. Then run this again."
    exit 1
  }
  [ "$(git rev-parse HEAD)" != "$(git rev-parse origin/main)" ] || { echo "Everything is on main."; exit 0; }
  tools/check.py || exit 1
  # The hook finds that everything passed.
  git push origin HEAD:main && exit 0
  git fetch -q origin main || exit 1
  # Then it failed for another reason.
  ! git merge-base --is-ancestor origin/main HEAD || exit 1
  echo "Somebody else pushed meanwhile. Once more, on top of that."
done
echo "Others were faster ten times. Run this again."
exit 1
