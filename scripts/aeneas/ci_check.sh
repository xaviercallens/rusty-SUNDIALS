#!/usr/bin/env bash
# SPDX-License-Identifier: BSD-3-Clause
# The whole Aeneas gate, in one place so that CI and a developer run the same
# thing. Every step must succeed; any failure fails the script (set -e), and
# the final line is printed only when all three steps ran.
#
#   AENEAS_DIR=<unpacked Aeneas release> scripts/aeneas/ci_check.sh
#
# 1. translate_math.sh --check : SundialsMath.lean is exactly what Charon and
#    Aeneas produce from the current Rust source (fails when stale, or when the
#    translation contains an `axiom` or lost a function).
# 2. lake build --wfail        : every proof checks, no warning (so no `sorry`).
# 3. check_axioms.sh --check   : only propext, Classical.choice, Quot.sound,
#    no sorry/admit/native_decide/bv_decide, AXIOMS.txt up to date.
set -euo pipefail

root=$(cd "$(dirname "$0")/../.." && pwd)
: "${AENEAS_DIR:?set AENEAS_DIR to an unpacked Aeneas release}"
[ -s "$root/proofs/aeneas/SundialsMathProofs.lean" ] || {
  echo "proofs/aeneas/SundialsMathProofs.lean is missing or empty" >&2
  exit 1
}

"$root/scripts/aeneas/translate_math.sh" --check
(cd "$root/proofs/aeneas" && lake build --wfail)
"$root/scripts/aeneas/check_axioms.sh" --check
echo "aeneas gate: translation up to date, proofs build with --wfail, standard axioms only"
