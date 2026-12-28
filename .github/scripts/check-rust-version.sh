#!/usr/bin/env bash
# Fail when the rust-version Cargo.toml declares is lower than the one a
# locked dependency declares, or when it declares none. Cargo checks each
# package against the toolchain in use, never against one another, so a
# dependency update can raise what the build needs while the declared line
# stays behind. A dependency that declares nothing is not counted; building
# with the declared toolchain, as CI does next, is what holds those.
#
# Usage: check-rust-version.sh [metadata.json]
#   metadata.json  what `cargo metadata --format-version 1` printed; without
#                  it the locked dependencies of the current package are read.
set -euo pipefail

if [ "$#" -gt 0 ]; then
  metadata="$(cat "$1")"
else
  metadata="$(cargo metadata --locked --format-version 1)"
fi

printf '%s\n' "$metadata" | jq -r '
  def parts: split(".") | map(tonumber) | . + [0, 0] | .[0:3];
  .resolve.root as $root
  | [.packages[] | select(.id == $root)] as $own
  | ($own[0].rust_version) as $declared
  | if ($own | length) != 1 then
      "the dependencies have no root package to read rust-version from\n"
      | halt_error(1)
    elif $declared == null then
      "Cargo.toml declares no rust-version\n" | halt_error(1)
    else
      [ .packages[]
        | select(.id != $root and .rust_version != null)
        | select((.rust_version | parts) > ($declared | parts))
        | "\(.name) needs Rust \(.rust_version)" ]
      | if length > 0 then
          (["Cargo.toml declares rust-version \($declared), but:"] + .
           | join("\n") + "\n") | halt_error(1)
        else
          "rust-version \($declared) covers every locked dependency"
        end
    end'
