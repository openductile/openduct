#!/usr/bin/env bash
# Copyright 2026 Ductile AI, Inc
# SPDX-License-Identifier: Apache-2.0
#
# THE SAME CODE IS CHECKED ONCE. A pull request merges here only when its branch is level with main and every check
# has passed on it, and it merges as one commit: that commit on main holds exactly the files the pull request's last
# commit held. CI then ran every check on main a second time - about two and a half machine-hours for a result
# already known.
#
# The first job of ci.yml runs this on a push. It finds the merged pull request this commit came from, compares the
# commit's tree (git's hash of the whole checkout, byte for byte) with the tree of the pull request's last commit,
# and looks for a finished CI run on that commit in which every job passed. All three true: carried=true, and the
# checks are not run again. Anything else - no pull request, other files, a job that failed or did not run, GitHub
# not answering - carried=false and every check runs as before. It never fails a run.
#
#   GH_TOKEN, GITHUB_REPOSITORY, GITHUB_SHA; writes carried= and from= to GITHUB_OUTPUT.
set -uo pipefail

out() {
  echo "$2"
  if [ -n "${GITHUB_OUTPUT:-}" ]; then
    { echo "carried=$1"; echo "from=${3:-}"; } >> "$GITHUB_OUTPUT"
  fi
  exit 0
}

repo="$GITHUB_REPOSITORY"
sha="$GITHUB_SHA"
tree="$(git rev-parse "$sha^{tree}" 2>/dev/null)" || out false "this commit is not in the checkout: every check runs"

heads="$(gh api "repos/$repo/commits/$sha/pulls" --jq '.[] | select(.merged_at != null) | .head.sha' 2>/dev/null)" ||
  out false "could not read this commit's pull request: every check runs"
[ -n "$heads" ] || out false "no merged pull request holds this commit: every check runs"

for head in $heads; do
  head_tree="$(gh api "repos/$repo/git/commits/$head" --jq .tree.sha 2>/dev/null)" || continue
  if [ "$head_tree" != "$tree" ]; then
    echo "the pull request's last commit $head holds other files"
    continue
  fi
  # Chosen here, not by the query's status filter: that filter left out a finished green run when this was written.
  runs="$(gh api "repos/$repo/actions/workflows/ci.yml/runs?head_sha=$head&per_page=50" \
    --jq '.workflow_runs | map(select(.event == "pull_request" and .status == "completed" and .conclusion == "success"))
          | sort_by(.run_number) | reverse | .[].id' 2>/dev/null)" || continue
  for run in $runs; do
    # Every job of that run passed: none failed, none was skipped, and the run was a whole one - except the full test
    # (ci.yml `full`, its shards, and `release`), which runs only when started by hand and is skipped on every pull
    # request, and the container image (with Docker Compose and Kubernetes, which run it) and fuzzing, which in a
    # private repository run only before a release. A
    # matrix job skipped whole is named with its expressions unread ("shard ${{ matrix.shard }}"), so the shards are
    # known by the start of their name.
    verdict="$(gh api "repos/$repo/actions/runs/$run/jobs?filter=latest&per_page=100" \
      --jq '[.jobs | length, ([.[] | select(.conclusion != "success"
                                and (.conclusion != "skipped"
                                     or ((.name | startswith("Integration tests, shard") or . == "Release builds"
                                          or . == "Integration tests and release builds"
                                          or . == "The container image" or . == "Fuzzing"
                                          or . == "Docker Compose" or . == "Kubernetes") | not)))]
             | length)] | join(" ")' 2>/dev/null)" || continue
    jobs="${verdict%% *}"
    not_passed="${verdict##* }"
    if [ "${jobs:-0}" -ge 10 ] && [ "$not_passed" = 0 ]; then
      out true "the same files as $head, where all $jobs jobs passed (run $run): not run again" "$head"
    fi
    echo "run $run on $head: $not_passed of ${jobs:-0} jobs did not pass"
  done
done
out false "no finished run with every job passed on the same files: every check runs"
