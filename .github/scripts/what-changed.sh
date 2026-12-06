#!/usr/bin/env bash
# Copyright 2026 Ductile AI, Inc
# SPDX-License-Identifier: Apache-2.0
#
# HOW MUCH OF CI A CHANGE NEEDS: a change to two pages of documentation need not run every test. Writes
# `scope` and `crates` to $GITHUB_OUTPUT:
#   docs    every file is under docs/ or a Markdown file at the top: only the tests that read the documentation run
#   crates  every other file is inside crates/<dir>/: those crates and every crate that depends on them are tested
#           (`crates` holds the directories), and the jobs that build the program run as always
#   full    anything else - the workflows, Cargo.lock, the toolchain, vendor/, ui/, templates/, deploy/, a new
#           branch, the weekly run, a run started by hand: everything, as before
# A pull request is judged by all of its files; a push by what it changed since the commit before it.
set -euo pipefail

out() { printf 'scope=%s\ncrates=%s\n' "$1" "$2" >> "${GITHUB_OUTPUT:-/dev/stdout}"; echo "scope: $1${2:+ ($2)} - $3"; exit 0; }

if [ -n "${CHANGED_FILES:-}" ]; then
  files=$CHANGED_FILES # a list given by hand, to try the rules below
else
  case "$GITHUB_EVENT_NAME" in
    pull_request)
      files=$(gh api --paginate "repos/$GITHUB_REPOSITORY/pulls/$PR/files" --jq '.[] | .filename, (.previous_filename // empty)') \
        || out full "" "the pull request's files could not be listed" ;;
    push)
      [[ "$BEFORE" =~ ^0*$ ]] && out full "" "a new branch: no commit before it to compare with"
      files=$(gh api "repos/$GITHUB_REPOSITORY/compare/$BEFORE...$GITHUB_SHA" --jq '.files[] | .filename, (.previous_filename // empty)') \
        || out full "" "the push's files could not be listed"
      # The compare API lists at most 300 files: past that the list is not the whole change.
      [ "$(printf '%s\n' "$files" | grep -c .)" -lt 300 ] || out full "" "300 files or more" ;;
    *) out full "" "a $GITHUB_EVENT_NAME run checks everything" ;;
  esac
fi
[ -n "$files" ] || out full "" "no changed files were listed"

docs_only=yes crates=""
while IFS= read -r f; do
  [ -n "$f" ] || continue
  if [[ "$f" == docs/* || ( "$f" == *.md && "$f" != */* ) ]]; then
    continue
  elif [[ "$f" =~ ^crates/([^/]+)/ ]]; then
    docs_only=no
    crates="$crates ${BASH_REMATCH[1]}"
  else
    out full "" "$f is outside docs/ and crates/"
  fi
done <<< "$files"

[ "$docs_only" = yes ] && out docs "" "documentation only"
crates=$(printf '%s\n' $crates | sort -u | tr '\n' ' ' | sed 's/ $//')
out crates "$crates" "only crates changed"
