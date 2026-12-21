#!/usr/bin/env bash
# SPDX-License-Identifier: BSD-3-Clause
# Translate sundials_core::generated::sundials_math::suni_power_i and
# sundials_core::generated::sundials_band::row to Lean 4
# with Charon and Aeneas, into proofs/aeneas/SundialsMath.lean.
#
#   AENEAS_DIR=<unpacked aeneas-linux-x86_64.tar.gz> scripts/aeneas/translate_math.sh [--check]
#
# Needs the Aeneas release nightly-2026.12.20-ab0f217 (the commit named in
# proofs/aeneas/lakefile.lean) and the Rust nightly named in
# $AENEAS_DIR/rust-toolchain. --check: do not overwrite, fail if the
# translation differs from the committed file. In both modes the script
# fails if the translation contains an `axiom` (Aeneas emits one for every
# Rust item it cannot model).
set -euo pipefail

root=$(cd "$(dirname "$0")/../.." && pwd)
: "${AENEAS_DIR:?set AENEAS_DIR to an unpacked Aeneas release}"
out="$root/target/aeneas-math"
mkdir -p "$out"

(cd "$root/crates/sundials-core" &&
  CARGO_TARGET_DIR="$out/cargo" "$AENEAS_DIR/charon" cargo --preset=aeneas \
    --start-from 'sundials_core::generated::sundials_math::suni_power_i' \
    --start-from 'sundials_core::generated::sundials_band::row' \
    --dest-file "$out/sundials_core.llbc")
"$AENEAS_DIR/aeneas" -backend lean -dest "$out" "$out/sundials_core.llbc"

gen="$out/SundialsCore.lean"
if grep -nE '^(@\[[^]]*\] )?axiom ' "$gen"; then
  echo "the translation contains an axiom (an item Aeneas cannot model)" >&2
  exit 1
fi

# A translation that silently lost a function would make the proofs vacuous.
for def in generated.sundials_math.suni_power_i generated.sundials_band.row; do
  grep -q "^def $def\$\|^def $def " "$gen" || {
    echo "the translation does not define $def" >&2
    exit 1
  }
done

if [ "${1:-}" = "--check" ]; then
  diff -u "$root/proofs/aeneas/SundialsMath.lean" "$gen"
  echo "proofs/aeneas/SundialsMath.lean is up to date"
else
  cp "$gen" "$root/proofs/aeneas/SundialsMath.lean"
  echo "wrote proofs/aeneas/SundialsMath.lean"
fi
