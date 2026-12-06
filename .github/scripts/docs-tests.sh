#!/usr/bin/env bash
# Copyright 2026 Ductile AI, Inc
# SPDX-License-Identifier: Apache-2.0
#
# THE TESTS THAT READ THE DOCUMENTATION, for a change to it alone (what-changed.sh: scope docs): the test files under
# crates/*/tests that open a page of it by its path - `../docs/<page>` from the crate, or "docs/<page>.md" from the
# repository's root - so the examples a page shows still run and the numbers it states are still true, without the
# rest of the workspace being built and tested. A mention in a comment, or a test's own folder that happens to be
# called docs/, is not a reading. Found anew on each run, so a new test that reads a page is never left out. One
# `cargo test` per file: naming the file builds only it, not every test program of its crate.
set -euo pipefail

found=0
for file in $(git grep -l -E '(\.\./)+docs/|"docs/[^"]+\.md"' -- 'crates/*/tests/*.rs'); do
  dir=$(dirname "$(dirname "$file")")
  package=$(sed -n 's/^name *= *"\(.*\)"/\1/p' "$dir/Cargo.toml" | head -1)
  test=$(basename "$file" .rs)
  echo "::group::$package: tests/$test.rs"
  cargo test --locked -p "$package" --test "$test"
  echo "::endgroup::"
  found=$((found + 1))
done
[ "$found" -gt 0 ] || { echo "no test reads the documentation - the docs scope would check nothing" >&2; exit 1; }
echo "$found test files that read the documentation passed"
