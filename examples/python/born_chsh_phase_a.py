#!/usr/bin/env python3
"""Independent Python 3 stdlib cross-validator for Born-CHSH Phase A (N1-N4, P1, P3).

Zero external dependencies. Mirrors `examples/born_chsh_phase_a.rs` and prints
12-digit values so Rust <-> Python concordance can be verified to <= 1e-8.
"""

import hashlib
import math
from pathlib import Path


def s_classical(w: float, phi: float) -> float:
    c = math.cos(phi)
    if c >= 0.0:
        return 3.0 + w * c
    wc = w * abs(c)
    return 3.0 + wc - 2.0 * min(wc, 1.0)


def s_born_unconstrained(w: float, phi: float):
    def f(theta: float) -> float:
        t1 = math.sqrt(max(0.0, 2.0 + 2.0 * math.cos(theta)))
        t2 = math.sqrt(max(0.0, 1.0 + w * w + 2.0 * w * math.cos(theta + phi)))
        return t1 + t2

    n = 4096
    best_th = -math.pi
    best_val = -1e18
    for i in range(n + 1):
        th = -math.pi + 2.0 * math.pi * i / n
        v = f(th)
        if v > best_val:
            best_val = v
            best_th = th
    h = 2.0 * math.pi / n
    a, b = best_th - h, best_th + h
    inv_phi = (math.sqrt(5.0) - 1.0) / 2.0
    for _ in range(80):
        c = b - inv_phi * (b - a)
        d = a + inv_phi * (b - a)
        if f(c) > f(d):
            b = d
        else:
            a = c
    th_opt = 0.5 * (a + b)
    return f(th_opt), th_opt


def s_born_symplectic_floor(w: float, delta: float) -> float:
    if delta >= 1.0:
        return 1.0 + w
    max_r = math.sqrt(1.0 - delta * delta)

    def eval_pt(r0: float, r1: float) -> float:
        min_re = r0 * r1 - math.sqrt(max(0.0, (1.0 - r0 * r0) * (1.0 - r1 * r1)))
        return r0 + r1 + math.sqrt(max(0.0, 1.0 + w * w - 2.0 * w * min_re))

    steps = 200
    best = -1e18
    br0 = br1 = 0.0
    for i in range(steps + 1):
        r0 = -max_r + 2.0 * max_r * i / steps
        for j in range(steps + 1):
            r1 = -max_r + 2.0 * max_r * j / steps
            v = eval_pt(r0, r1)
            if v > best:
                best = v
                br0, br1 = r0, r1

    step = 2.0 * max_r / steps
    for _ in range(60):
        improved = False
        for dr0 in (-step, 0.0, step):
            for dr1 in (-step, 0.0, step):
                nr0 = min(max_r, max(-max_r, br0 + dr0))
                nr1 = min(max_r, max(-max_r, br1 + dr1))
                v = eval_pt(nr0, nr1)
                if v > best:
                    best = v
                    br0, br1 = nr0, nr1
                    improved = True
        if not improved:
            step *= 0.5
    return best


def run_negative_controls():
    print("=== PYTHON — TÉMOINS NÉGATIFS (N1 à N4) ===")
    for w in (0.2, 1.0 / 3.0, 1.0):
        sc = s_classical(w, 0.0)
        sb, _ = s_born_unconstrained(w, 0.0)
        diff = abs(sb - sc)
        assert diff < 1e-10, f"Échec N1 w={w}: {diff}"
        print(f"  [OK] N1 (Φ=0, w={w:.4f}): S^C={sc:.12f}, S^B={sb:.12f}, |Δ|={diff:.2e}")

    for phi in (0.0, math.pi / 2.0, math.pi):
        sc = s_classical(0.0, phi)
        sb, _ = s_born_unconstrained(0.0, phi)
        assert abs(sb - 3.0) < 1e-10 and abs(sc - 3.0) < 1e-10, f"Échec N2 phi={phi}"
        print(f"  [OK] N2 (w=0, Φ={phi:.4f}): S^C={sc:.12f}, S^B={sb:.12f}")

    s_n3 = s_born_symplectic_floor(1.0 / 3.0, 1.0)
    lean_n3 = 8.0 / 3.0 - 1.0 / 6.0
    assert s_n3 <= 4.0 / 3.0 + 1e-10 and s_n3 < lean_n3, f"Échec N3: {s_n3}"
    print(
        f"  [OK] N3 (δ=1, w=1/3): S_max={s_n3:.12f} <= 4/3 ({4/3:.12f}) < Borne Lean ({lean_n3:.12f})"
    )

    sc_n4 = s_classical(0.25, math.pi)
    sb_n4, _ = s_born_unconstrained(0.25, math.pi)
    assert abs(sb_n4 - sc_n4) < 1e-10, f"Échec N4: {sb_n4 - sc_n4}"
    print(f"  [OK] N4 (w=0.25, Φ=π): S^C={sc_n4:.12f}, S^B={sb_n4:.12f}, Δ={sb_n4-sc_n4:.2e}")


if __name__ == "__main__":
    prereg = Path("examples/PREREG_BORN_CHSH_PHASE_A.md")
    if prereg.exists():
        h = hashlib.sha256(prereg.read_bytes()).hexdigest()
        print(f"PREREG_RUNTIME_SHA256={h}")
    run_negative_controls()
    print("\n=== PYTHON — PRÉDICTIONS P1 ET P3 ===")
    sb_p1, _ = s_born_unconstrained(0.05, math.pi / 2.0)
    sc_p1 = s_classical(0.05, math.pi / 2.0)
    assert sb_p1 > sc_p1 + 1e-4, "Échec P1"
    print(
        f"  [OK] P1 (w=0.05, Φ=π/2): S^B={sb_p1:.12f} > S^C={sc_p1:.12f} (avantage={sb_p1 - sc_p1:+.12e})"
    )
    for delta in (0.0, 0.2, 0.4, 0.6, 1.0):
        s_p3 = s_born_symplectic_floor(1.0 / 3.0, delta)
        lean_bound = 8.0 / 3.0 - (delta ** 4) / 6.0
        assert s_p3 <= lean_bound + 1e-9, f"VIOLATION BORNE LEAN P3 à δ={delta}"
        print(f"  [OK] P3 (w=1/3, δ={delta:.1f}): S_max={s_p3:.12f} <= Borne Lean ({lean_bound:.12f})")
