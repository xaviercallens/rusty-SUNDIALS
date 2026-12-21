<!-- SPDX-License-Identifier: BSD-3-Clause -->
# Aeneas translation of a rusty-SUNDIALS brick

`SundialsMath.lean` is generated: Charon and Aeneas translate the Rust
function `sundials_core::generated::sundials_math::suni_power_i`
(`crates/sundials-core/src/generated/sundials_math.rs`, the SUNDIALS C helper
`SUNIpowerI`) to Lean 4. Nobody edits it by hand. `SundialsMathProofs.lean`
proves theorems about that generated code: "this Rust function has property
P", proved on its translation.

A statement `f x ⦃ r => P r ⦄` means that the translated `f x` returns a value
(no arithmetic overflow, no panic: Aeneas turns each into a failure) and that
the value satisfies `P`.

## What is proved

| Theorem (namespace `sundials_core.math.proof`) | Statement |
|---|---|
| `suni_power_i_spec` | For **every** `base` and `exponent` (`i32`, including negative values and `i32::MIN`): no panic (the loop counter `i += 1` never overflows), and the result, as an integer, is `Int.bmod (base ^ n) 2^32` with `n = max(exponent, 0)`: `base^n` wrapped to the two's-complement `i32` range, as `wrapping_mul` does. |
| `suni_power_i_exact` | When `-2^31 ≤ base^n < 2^31`: the result is exactly `base^n`. |
| `suni_power_i_nonpos` | When `exponent ≤ 0`: the result is `1` (the C loop runs zero times). |
| `row_spec` (`generated::sundials_band::row`, the compact-band offset `i + smu - j` on `usize`) | When `i + smu` fits in a `usize` and `j ≤ i + smu`: no panic and `result + j = i + smu`. |
| `row_ok_imp` | Converse: if `row` returns a value, `i + smu` did not overflow and `j ≤ i + smu`; so the precondition of `row_spec` is exactly the no-panic condition. |
| `suni_power_i_loop_spec` | Loop invariant: after `i` iterations, `prod = Int.bmod (base^i) 2^32`, and the loop terminates. |

What the proofs rest on:

- **Standard axioms only.** `AXIOMS.txt` is the `#print axioms` output of
  every theorem. Each depends on `propext`, `Classical.choice` and
  `Quot.sound` at most. There is no `sorry`, `admit`, `native_decide` or
  `bv_decide`. `scripts/aeneas/check_axioms.sh` checks this.
- **No axiom in the translation.** `scripts/aeneas/translate_math.sh` fails if
  the generated file contains an `axiom` (Aeneas emits one for every Rust item
  it cannot model).
- **The model of Rust is Aeneas's**, the Aeneas Lean library at the commit
  named in `lakefile.lean`. Nothing is said about `rustc` or LLVM.

## The Rust change this needed

The former body was `(0..exponent).fold(1_i32, |acc, _| acc.wrapping_mul(base))`
after an early `return 1` for `exponent < 1`. Aeneas has no model of
`Iterator::fold` with a closure. The function is now a plain `while` loop
with the same C semantics. The host test
`suni_power_i_matches_the_fold_version` compares it with the old version (and
with `i32::wrapping_pow`) on 18 edge-case bases times 116 exponents plus
20 000 pseudo-random pairs.

## Why not a floating-point brick (vector norm, step-size control)

The intended targets (`nvector` serial norms, `cvode::step::compute_eta`,
`sundials_core::math::wrms_norm`) are all `f64` code. With the Aeneas release
below, running Charon and Aeneas on `sundials_core::math` gives:

- `F64` is an opaque type: every operation (`abs`, `sqrt`, `powi`, `min`,
  `max`, `clamp`, `*`, `EPSILON`, `MAX`, …) becomes an `axiom` with no
  specification, so no theorem about the value, or even about the absence of
  panics, can be proved without adding axioms.
- A float literal (`return 0.0;` in `wrms_norm`) is refused: "Improperly typed
  constant value", and the body of the function is not translated.
- `Iterator::zip`, `map` and `sum`, used by every norm, have no model either
  (Aeneas warns that the fields are missing and emits axioms).

So no float function of rusty-SUNDIALS can be proved through Aeneas today
without an IEEE-754 model in its Lean library. `suni_power_i` is the closest
extractable function: an integer helper of the same SUNDIALS math module.

## CI

`.github/workflows/aeneas.yml` runs `scripts/aeneas/ci_check.sh` on every pull
request and push to `main` (no path filter): `translate_math.sh --check`, then
`lake build --wfail`, then `check_axioms.sh --check`, stopping at the first
failure. It fails when `SundialsMath.lean` is stale against the Rust source,
when the translation contains an `axiom` or lost a function, when a proof
fails or warns (a `sorry` is a warning), or when a theorem depends on an axiom
other than `propext`, `Classical.choice`, `Quot.sound`. Make the job
"Aeneas translation, proofs and axioms" a required check in the branch
protection of `main`.

## Reproduce

1. Unpack `aeneas-linux-x86_64.tar.gz` from the Aeneas release
   `nightly-2026.12.20-ab0f217` into `$AENEAS_DIR` and install the Rust
   nightly named in `$AENEAS_DIR/rust-toolchain` (components `rustc-dev`,
   `llvm-tools`, `rust-src`).
2. `AENEAS_DIR=... scripts/aeneas/translate_math.sh --check` re-runs the
   translation; it fails if the result differs from `SundialsMath.lean` or
   contains an `axiom`.
3. In `proofs/aeneas/`: `lake exe cache get`, then `lake build --wfail`.
4. `scripts/aeneas/check_axioms.sh --check`.
