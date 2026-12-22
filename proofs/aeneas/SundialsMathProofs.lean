-- SPDX-License-Identifier: BSD-3-Clause
import SundialsMath
open Aeneas Aeneas.Std Result ControlFlow

/-!
# `suni_power_i`: no panic, and the result is `base ^ exponent` modulo `2^32`

`SundialsMath.lean` is the Aeneas translation of
`sundials_core::generated::sundials_math::suni_power_i`
(`crates/sundials-core/src/generated/sundials_math.rs`), the SUNDIALS C helper
`SUNIpowerI`: `prod = 1; for (i = 1; i <= exponent; i++) prod *= base;`.

A statement `f x ⦃ r => P r ⦄` means that the translated `f x` returns a value
(no arithmetic overflow, no panic: Aeneas turns each into a failure) and that
the value satisfies `P`.
-/

namespace sundials_core.math.proof

/-- Loop invariant: after `i` iterations, `prod` holds `base ^ i` reduced to the
signed 32-bit range (`Int.bmod`, two's-complement wrap-around). -/
theorem suni_power_i_loop_spec (base exponent prod i : I32)
    (hi0 : 0 ≤ i.val) (hie : i.val ≤ max exponent.val 0)
    (hp : prod.val = Int.bmod (base.val ^ i.val.toNat) (2 ^ 32)) :
    generated.sundials_math.suni_power_i_loop base exponent prod i ⦃ r =>
      r.val = Int.bmod (base.val ^ exponent.val.toNat) (2 ^ 32) ⦄ := by
  unfold generated.sundials_math.suni_power_i_loop
  apply loop.spec_decr_nat (fun p => (exponent.val - p.2.val).toNat)
    (fun p => 0 ≤ p.2.val ∧ p.2.val ≤ max exponent.val 0 ∧
      p.1.val = Int.bmod (base.val ^ p.2.val.toNat) (2 ^ 32))
  · rintro ⟨q, j⟩ ⟨hj0, hje, hq⟩
    unfold generated.sundials_math.suni_power_i_loop.body
    simp only at hj0 hje hq
    step*
    · have hlt' : j.val < exponent.val := ‹j < exponent›
      have ht : i1.val.toNat = j.val.toNat + 1 := by omega
      refine ⟨by omega, by omega, ?_, by omega⟩
      rw [prod1_post, core.num.I32.wrapping_mul_val_eq, hq, ht, pow_succ base.val]
      exact Int.bmod_mul_bmod
    · have hge' : ¬ j.val < exponent.val := ‹¬ j < exponent›
      have hje' : j.val.toNat = exponent.val.toNat := by omega
      rw [hq, hje']
  · exact ⟨hi0, hie, hp⟩

/-- **`suni_power_i` never panics and returns `base ^ exponent` modulo `2^32`.**
For every `base` and `exponent` (including negative ones and `i32::MIN`): the
loop counter does not overflow, and the result, as an integer, is
`base ^ n` reduced to `[-2^31, 2^31)` with `n = max exponent 0`. In particular
the result is `1` when `exponent < 1`, as in SUNDIALS. -/
theorem suni_power_i_spec (base exponent : I32) :
    generated.sundials_math.suni_power_i base exponent ⦃ r =>
      r.val = Int.bmod (base.val ^ exponent.val.toNat) (2 ^ 32) ⦄ := by
  unfold generated.sundials_math.suni_power_i
  apply suni_power_i_loop_spec
  · simp
  · simp
  · simp

/-- Without wrap-around: when `base ^ exponent` fits in an `i32`, the result is
exactly `base ^ exponent`. -/
theorem suni_power_i_exact (base exponent : I32)
    (hlo : -(2 ^ 31) ≤ base.val ^ exponent.val.toNat)
    (hhi : base.val ^ exponent.val.toNat < 2 ^ 31) :
    generated.sundials_math.suni_power_i base exponent ⦃ r =>
      r.val = base.val ^ exponent.val.toNat ⦄ := by
  apply WP.spec_mono (suni_power_i_spec base exponent)
  intro r hr
  rw [hr]
  apply Int.bmod_eq_of_le <;> omega

/-- A negative or zero exponent gives `1`. -/
theorem suni_power_i_nonpos (base exponent : I32) (h : exponent.val ≤ 0) :
    generated.sundials_math.suni_power_i base exponent ⦃ r => r.val = 1 ⦄ := by
  apply WP.spec_mono (suni_power_i_spec base exponent)
  intro r hr
  have : exponent.val.toNat = 0 := by omega
  rw [hr, this, pow_zero]
  rfl


/-!
# `row`: the compact-band row offset `ROW(i,j,smu) = i - j + smu`

`row` (`crates/sundials-core/src/generated/sundials_band.rs`) is
`i + smu - j` on `usize`. In debug builds Rust panics when `i + smu`
overflows or when `j > i + smu`; Aeneas turns both into a failure.
-/

/-- **`row` does not panic when `j ≤ i + smu` and `i + smu` fits in a `usize`,
and returns exactly `i + smu - j`** (as an integer: `r + j = i + smu`). -/
theorem row_spec (i j smu : Usize)
    (hov : i.val + smu.val ≤ Usize.max) (hj : j.val ≤ i.val + smu.val) :
    generated.sundials_band.row i j smu ⦃ r =>
      r.val + j.val = i.val + smu.val ⦄ := by
  unfold generated.sundials_band.row
  step*

/-- Converse: if `row` returns a value, then `i + smu` did not overflow and
`j ≤ i + smu`. So the precondition of `row_spec` cannot be dropped: `row`
fails (panics in a debug build) exactly outside it. -/
theorem row_ok_imp (i j smu r : Usize)
    (h : generated.sundials_band.row i j smu = ok r) :
    i.val + smu.val ≤ Usize.max ∧ j.val ≤ i.val + smu.val := by
  unfold generated.sundials_band.row at h
  have ha := UScalar.add_equiv i smu
  split at ha
  · rename_i z heq
    rw [Result.match.isOk] at heq
    rw [heq] at h
    simp only [bind_ok] at h
    have hs := UScalar.sub_equiv z j
    split at hs
    · rename_i t heq2
      rw [Result.match.isOk] at heq2
      obtain ⟨hz1, hz2, _⟩ := ha
      obtain ⟨hs1, hs2, _⟩ := hs
      have hm : Usize.max + 1 = 2 ^ UScalarTy.Usize.numBits := by
        simp [Usize.max, Usize.numBits]
      omega
    · rename_i e heq2
      rw [Result.match.isVis] at heq2
      rw [heq2] at h
      simp at h
    · exact hs.elim
  · rename_i e heq
    rw [Result.match.isVis] at heq
    rw [heq] at h
    simp at h
  · exact ha.elim

end sundials_core.math.proof
