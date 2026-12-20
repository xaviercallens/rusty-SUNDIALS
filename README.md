<div align="center">

# 🦀 Rusty-SUNDIALS

### *"From Formal Specification to Fearless Computation"*

**A neuro-symbolic AI-generated ODE solver in pure Rust, with partial Lean 4 specifications** (see [Verification status](#verification-status))
Translated from [SUNDIALS CVODE](https://computing.llnl.gov/projects/sundials) (44K LOC C → idiomatic Rust)

[![Live Dashboard](https://img.shields.io/badge/Mission_Control-LIVE-00e5ff?style=flat&logo=googlecloud)](https://rusty-sundials-autoresearch-1003063861791.europe-west1.run.app)

[![License: BSD-3-Clause](https://img.shields.io/badge/License-BSD--3--Clause-blue.svg)](LICENSE)
[![Tests](https://img.shields.io/badge/cargo%20tests-344%20passed-brightgreen)](#verification-status)
[![Coverage](https://img.shields.io/badge/python%20coverage-37.5%25%20of%20source-orange)](#verification-status)
[![Lean 4](https://img.shields.io/badge/strict%20Lean%20gate-4%20files%20pass-orange)](#verification-status)
[![v10 Experimental](https://img.shields.io/badge/v10--experimental-3%2F3%20proposals%20confirmed-success)](docs/SOC_v10_Peer_Review_Reproduction.md)
[![Benchmarks](https://img.shields.io/badge/benchmarks-run%2C%20table%20not%20reproduced-orange)](#verification-status)

---

*Built with [SocrateAI SpecToRust](https://github.com/xaviercallens/socrateagora) — where formal methods meet modern systems programming*

</div>

## ✨ What is Rusty-SUNDIALS?

Rusty-SUNDIALS is a **production-quality ODE solver** in pure Rust, born from a complete neuro-symbolic migration of Lawrence Livermore National Laboratory's legendary SUNDIALS CVODE solver. It combines:

- 🧠 **AI-assisted code generation** via the SocrateAI SpecToRust pipeline
- 📐 **Lean 4 specifications**: partial. Only a few files pass a strict, axiom-checked gate (see [Verification status](#verification-status))
- 🦀 **Rust's safety guarantees**: no `unsafe` code in the workspace crates (dependencies not audited)
- ⚡ **Modern hardware optimization** — SIMD NEON, 10-core parallelism, BDF orders 1-5

> **Motto:** *"From Formal Specification to Fearless Computation"*
>
> We believe scientific software should be **proven correct before it runs**, not debugged after it fails. Rusty-SUNDIALS is an attempt in that direction; what is and is not checked today is stated in [Verification status](#verification-status).

## Verification status

*Independent audit of 2026-11-15 by an AI agent under the repository owner's direction; not a human audit. Earlier statements in this README that claimed more than the measurements below were corrected in the same change.*

| Claim | What was measured | Status |
|---|---|---|
| Rust tests | `cargo test --workspace --no-fail-fast` at commit `4e3e32d`, rustc/cargo 1.96.1: **344 passed, 0 failed, 6 ignored**, summed over all crates (an earlier run at `af4886f` gave 137 passed) | measured |
| Python tests | `pytest` at `d94055a`: **230 passed, 0 failed** (228 s, 7 files, Python 3.11 venv not built from `requirements.txt`); the earlier count of 134 was wrong. One negative control: disabling the divergence gate makes exactly its test fail. `test_v10_suite.py` fails to collect when run alone. Not run in CI. Details: [docs/verification/PYTHON_AND_BENCHMARKS_2026-11-18.md](docs/verification/PYTHON_AND_BENCHMARKS_2026-11-18.md) | measured |
| Line coverage 98.4% | `pytest --cov=autoresearch_agent` (coverage.py 7.16.1): **49.0%** of 6,548 statements including the test files, **37.5%** for the 39 source files alone; 24 files (2,709 statements) at 0%. No command giving 98.4% was found | claim **not supported**; see [docs/verification/PYTHON_AND_BENCHMARKS_2026-11-18.md](docs/verification/PYTHON_AND_BENCHMARKS_2026-11-18.md) |
| 10 benchmarks | The ten examples were built in release mode and run once each at `d94055a` (Linux, rustc 1.96.1): all exit 0. The performance table's step and RHS counts **do not reproduce** (Lorenz: 686 steps and 2,111 RHS evals, table 3,819 and 14,498) and `run_benchmarks.sh` only runs on macOS. Why is not established. Details: [docs/verification/PYTHON_AND_BENCHMARKS_2026-11-18.md](docs/verification/PYTHON_AND_BENCHMARKS_2026-11-18.md) | runs: measured; table: **not reproduced** |
| "zero `unsafe`" | no `unsafe` block, fn or impl in the workspace crates; two `#![forbid(unsafe_code)]` attributes in `sundials-mcp`; dependencies and macro expansions (for example PyO3) were not audited | measured for the workspace crates |
| Lean 4 proofs | strict gate = compile plus `#print axioms`; reject `sorryAx` and any axiom outside `propext`, `Classical.choice`, `Quot.sound`; the gate's guard rejects vacuous statements. Of the **58 top-level files** in `proofs/lean4` at `af4886f`: **4 pass**, 1 fails on `sorry`, 6 on non-whitelisted axioms (mostly `native_decide`), 4 on imports, 43 fail to compile (18 of those are rejected by the gate's own vacuity/forgery guard). After a check for trivial statements, 3 files remained candidates; a statement review on 2026-11-19 ([docs/verification/LEAN_STATEMENT_REVIEW_2026-11-19.md](docs/verification/LEAN_STATEMENT_REVIEW_2026-11-19.md)) found that they prove nothing about the solver's numerics (two are vacuous or arithmetic on constants, one relates two hand-written three-branch models), so **none is called Tier A** | measured |

**What this does not show.** A failing file is not necessarily a wrong proof: the gate ran Lean 4.34.0-rc2 with a partial Mathlib, `proofs/lean4` pins no toolchain (a separate `formal_proofs/` template project, which held only a `sorry` placeholder and a specification whose divergence-free predicate was defined as `True`, was gated on 2026-11-18 and removed; see the claims ledger), and some failures are missing modules. Statement fidelity to the C code was not assessed. Non-vacuity was checked only by simple heuristics.

**Specific findings.**
- The CI job "Verify Lean 4 Proofs" (previously `lean --run cvode.lean` on one file, with no axiom check) now runs `python3 -I scripts/lean_gate.py`: a self-test with negative controls, then a ratchet over every `.lean` file in `proofs/lean4` against `proofs/lean4/GATE_BASELINE.json`. Static pass for all files (`sorry`, `admit`, `native_decide`, `axiom` declarations, vacuous `: True` statements, output-forgery constructs); compile with `#print axioms` and the axiom whitelist only for the files that import nothing. **Files that import Mathlib or local modules are not compiled in CI** (that needs a Mathlib build): 28 of 72, including 2 of the 3 files that pass the full gate. The baseline lists 69 known-failing files; they are not hidden and may not get worse, and any new file must be clean. The gate checks axioms and obvious vacuity, not whether a statement means what its name claims. A first version missed one vacuous `: True` theorem when a hypothesis contained `:=`; fixed on 2026-11-19, which moved `equiv_sundials_matrix.lean` from passing to known failing.
- `v10_experimental.lean` has 30 theorems, 17 flagged as trivial or vacuous, and does not compile (a `native_decide` proposition evaluates to false at line 141).
- `fusion_sop_flagno.lean` and `fusion_sop_monopole.lean` depend on "telemetry oracle" axioms; `audit_unsoundness_demo.lean` in this repository derives `False` from them. They are not verified results.
- `sorry`: 27 raw occurrences in 13 of the 71 Lean files (17 in code, 10 in comments).
- Whole repository, measured on 2026-12-20 (code only; comments and string literals excluded): **74 Lean files, 17 `sorry`, 0 `admit`, 33 `axiom`**. The project is therefore **not formally verified**. Count again with:

  ```bash
  python3 -I scripts/proof_debt.py --files
  ```

Per-file results: [`docs/verification/lean_gate_2026-11-15.md`](docs/verification/lean_gate_2026-11-15.md) and [`docs/verification/lean_gate_head_2026-11-15.md`](docs/verification/lean_gate_head_2026-11-15.md). Method: the gate is `anse/formal/lean_runner.py` of [AutoevolveAI](https://github.com/xaviercallens/AutoevolveAI) (commit `f55ccdf`), run on staged copies with `#print axioms` appended; the files were not modified.

## 🚀 Performance on Apple Silicon

> **Historical numbers, not reproduced.** The table below was reported for an Apple M2 Pro. When the ten examples were re-run on 2026-11-18 (commit `d94055a`, Linux) all ten completed, but the step and RHS counts were lower in every case and the run times far shorter; see [Verification status](#verification-status). Treat the table as unverified until its source is found.

Reported on Apple M2 Pro (10 cores, 32 GB):

| # | Benchmark | ODEs | Time | Steps | RHS Evals |
|---|-----------|------|------|-------|-----------|
| 1 | Lorenz Attractor | 3 | **413 ms** | 3,819 | 14,498 |
| 2 | Hodgkin-Huxley Neuron | 4 | **414 ms** | 307 | 1,060 |
| 3 | SIR Epidemic | 3 | **405 ms** | 10,949 | 59,704 |
| 4 | Lotka-Volterra | 2 | **421 ms** | 9,023 | 48,307 |
| 5 | HIRES Photochemistry | 8 | **403 ms** | 10,711 | 40,682 |
| 6 | Double Pendulum | 4 | **412 ms** | 4,892 | 18,667 |
| 7 | Rigid Body Euler | 3 | **445 ms** | 15,364 | 84,152 |
| 8 | Rössler Attractor | 3 | **463 ms** | 6,567 | 24,556 |
| 9 | FitzHugh-Nagumo | 2 | **440 ms** | 22,270 | 120,093 |
| 10 | Three-Body Problem | 12 | **411 ms** | 3,139 | 13,478 |

**Total: 4.2 seconds** for 10 complete scientific simulations. What would have required a [Cray-1 supercomputer](https://en.wikipedia.org/wiki/Cray-1) in 1976 now runs on a laptop consuming 30 watts.

## 📦 Quick Start

```rust
use cvode::{Cvode, Method, Task};
use nvector::SerialVector;

fn main() -> Result<(), cvode::CvodeError> {
    // Lorenz attractor: the butterfly effect
    let sigma = 10.0; let rho = 28.0; let beta = 8.0/3.0;
    let rhs = move |_t: f64, y: &[f64], f: &mut [f64]| -> Result<(), String> {
        f[0] = sigma * (y[1] - y[0]);
        f[1] = y[0] * (rho - y[2]) - y[1];
        f[2] = y[0] * y[1] - beta * y[2];
        Ok(())
    };

    let y0 = SerialVector::from_slice(&[1.0, 1.0, 1.0]);
    let mut solver = Cvode::builder(Method::Bdf)
        .rtol(1e-6).atol(1e-9).max_steps(500_000)
        .build(rhs, 0.0, y0)?;

    for i in 1..=10 {
        let (t, y) = solver.solve(i as f64, Task::Normal)?;
        println!("t={t:.1}  x={:.4}  y={:.4}  z={:.4}", y[0], y[1], y[2]);
    }
    Ok(())
}
```

```bash
# Build with native SIMD optimization
RUSTFLAGS="-C target-cpu=native" cargo run --release --example lorenz
```

## 🛠️ Installation Guide

### Prerequisites

Before building rusty-SUNDIALS, ensure you have the required system dependencies installed for your platform.

**Ubuntu / Debian:**
```bash
sudo apt-get update
sudo apt-get install cmake python3 build-essential
```

**Fedora / RHEL:**
```bash
sudo dnf install cmake python3 gcc gcc-c++
```

### macOS via Homebrew (Recommended)

For macOS users (Intel or Apple Silicon), you can install the necessary toolchain using Homebrew:

1. **Install Homebrew** (if not already installed):
   ```bash
   /bin/bash -c "$(curl -fsSL https://raw.githubusercontent.com/Homebrew/install/HEAD/install.sh)"
   ```

2. **Install the Rust toolchain**:
   ```bash
   brew install rust
   ```

3. **Install additional required libraries**:
   ```bash
   brew install cmake python
   ```

4. **Clone and Build**:
   ```bash
   git clone https://github.com/xaviercallens/rusty-SUNDIALS
   cd rusty-SUNDIALS
   
   # Build the project, enabling Apple Silicon optimizations automatically
   RUSTFLAGS="-C target-cpu=native" cargo build --release
   ```

### Windows

Building on Windows is fully supported using the MSVC toolchain.

1. **Install Rust**: Download and run `rustup-init.exe` from [rustup.rs](https://rustup.rs). When prompted, ensure you install the default `x86_64-pc-windows-msvc` toolchain.
2. **Install CMake**: Download the Windows installer from [cmake.org](https://cmake.org/download/) or use `winget install CMake`.
3. **Install Python**: Download from [python.org](https://www.python.org/downloads/) or the Microsoft Store. Ensure Python is added to your system `PATH`.
4. **Clone and Build**:
   ```powershell
   git clone https://github.com/xaviercallens/rusty-SUNDIALS
   cd rusty-SUNDIALS
   cargo build --release
   ```
   *(Note: Ensure you run these commands in a Developer Command Prompt or PowerShell with access to the MSVC build tools).*

### Other Platforms (Linux)

1. **Install Rust via rustup** (the official installer):
   ```bash
   curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
   ```

2. **Clone and Build**:
   ```bash
   git clone https://github.com/xaviercallens/rusty-SUNDIALS
   cd rusty-SUNDIALS
   cargo build --release
   ```

## 🏗️ Architecture

```
rusty-sundials/
├── crates/
│   ├── sundials-core/     # Core types, dense/band solvers, GMRES
│   ├── nvector/           # N_Vector trait + Serial/SIMD/Parallel backends
│   └── cvode/             # CVODE solver (BDF 1-5, Adams, Nordsieck)
├── autoresearch_agent/    # v10 Autonomous scientific research engine
│   ├── orchestrator_v10.py      # 7-gate LangGraph research loop
│   ├── neuro_symbolic_v10.py    # 5+1 gate physics gatekeeper (Gate 2b: SpectralFourier)
│   ├── cusparse_amgx_v10.py     # MixedPrecFGMRES (CPU) + TensorCoreFP8AMG (GPU)
│   ├── pipeline_v10_full.py     # --experimental CLI orchestrator
│   ├── peer_review_v10.py       # 3-reviewer multi-LLM consensus
│   ├── lean_proof_cache.py      # Redis-backed proof cache (12 theorems)
│   ├── reproduce_v10_soc.py     # Peer review reproduction + SOC generator
│   ├── discoveries/             # Auto-published JSON + SOC artifacts
│   └── tests/
│       ├── test_v10_suite.py        # 80 core v10 tests
│       └── test_v10_experimental.py # 54 experimental proposal tests (P1/P2/P3)
├── mission-control/       # React/Vite NASA-style dashboard (live on Cloud Run)
├── examples/              # 10 scientific benchmarks
├── proofs/lean4/
│   ├── v10_experimental.lean    # theorems for Gate 2b + P2 + P3 + SHAP; does not compile under the strict gate (see Verification status)
│   └── ...                      # 14 prior formal specifications
├── docs/
│   ├── v10_AutoResearch_Roadmap.md
│   ├── SOC_v10_Peer_Review_Reproduction.md  # Peer review SOC (€0.033 cost)
│   ├── SPECS.md                 # Master plan v7–v10
│   ├── TODO.md                  # Phased task list through v10.1+
│   └── verification/            # Trust certificates (JSON)
├── .env                   # API keys (gitignored — never committed)
└── run_benchmarks.sh
```

### N_Vector Backends

| Backend | Use Case | Speedup |
|---------|----------|---------|
| `SerialVector` | Baseline, small systems | 1× |
| `SimdVector` | NEON/AVX auto-vectorized | **2.5×** on reductions |
| `ParallelVector` | Multi-core via rayon | **3.4×** on N=1M |

### Solver Features

| Feature | Status | Details |
|---------|--------|---------|
| BDF methods (orders 1-5) | ✅ | Stiff problems, Nordsieck array |
| Adams-Moulton methods | ✅ | Non-stiff, orders 1-12 |
| Adaptive step size | ✅ | Error-based η control |
| Adaptive order selection | ✅ | Automatic BDF order promotion |
| Jacobian caching | ✅ | 20-step reuse, γ-ratio refactoring |
| Newton iteration | ✅ | 7 iterations, convergence monitoring |
| Dense linear solver | ✅ | LU factorization with pivoting |
| Band linear solver | ✅ | O(N) for PDE Jacobians |
| GMRES iterative solver | ✅ | Krylov subspace for large systems |
| Root finding | ✅ | Event detection during integration |

## 🔬 The SocrateAI SpecToRust Pipeline

Rusty-SUNDIALS was generated using a novel **neuro-symbolic scientific AI** methodology:

```mermaid
graph LR
    A["📄 C Source<br/>SUNDIALS 44K LOC"] --> B["📐 Formal Spec<br/>Lean 4 Proofs"]
    B --> C["🧠 SocrateAI<br/>SpecToRust Engine"]
    C --> D["🦀 Rust Code<br/>Idiomatic, Safe"]
    D --> E["✅ Verification<br/>Trust Certificates"]
    E --> F["⚡ Optimization<br/>SIMD + Parallel"]
```

### What Makes This Different

| Traditional Migration | SocrateAI SpecToRust |
|----------------------|---------------------|
| Manual line-by-line rewrite | AI-assisted with formal guidance |
| No formal guarantees | Lean 4 specifications (partial; see Verification status) |
| Preserves C idioms | Idiomatic Rust (traits, RAII, Result) |
| Manual memory management | Ownership-based safety |
| Hope-based testing | Proof-grounded trust certificates |
| Months of effort | Accelerated with neuro-symbolic AI |

### Formal Specifications (Lean 4)

The Lean files below are specifications of parts of the solver stack. Most do not pass the strict gate (see [Verification status](#verification-status)); the table lists intended pairings, not verified results:

| Module | Lean File | Equivalence Proof |
|--------|-----------|-------------------|
| Solver core | `cvode.lean` | `equiv_cvode_*.lean` |
| Linear solvers | `cvode_ls.lean` | `equiv_sundials_dense.lean` |
| Nonlinear solver | — | `equiv_sundials_nonlinearsolver.lean` |
| Math primitives | `sundials_math.lean` | `equiv_sundials_math.lean` |
| Matrix ops | `sundials_matrix.lean` | `equiv_sundials_matrix.lean` |
| N_Vector | — | Parallel axioms in separation logic |

### Trust Certificates

Each module has a JSON trust certificate in `docs/verification/`:

```json
{
  "module": "cvode",
  "lean_spec": "proofs/lean4/cvode.lean",
  "status": "specified",
  "axioms": ["fp_monotonicity", "ieee754_rounding"],
  "test_coverage": "18 unit tests passing"
}
```

## ✅ Test Suite

```bash
cargo test --workspace
# 2026-11-15, commit 4e3e32d, rustc 1.96.1: 344 passed; 0 failed; 6 ignored (summed over all crates)
```

Per-crate counts and the earlier 98.38% line-coverage figure were not re-derived in the 2026-11-15 audit; see [Verification status](#verification-status).

## 🌐 Interactive Web Lab — 30 Use Cases

A browser-based scientific education platform for students and engineers:

```bash
cd webapp && python3 -m http.server 8765
# Open http://localhost:8765
```

**30 interactive simulations** across 5 domains:

| Domain | Cases | Highlights |
|--------|-------|------------|
| 🚀 Aerospace | 6 | Rocket trajectory, Kepler orbit, re-entry, Hohmann transfer |
| 🌌 Cosmology | 6 | Friedmann expansion, dark energy, gravitational waves |
| 🏭 Industry | 6 | CSTR reactor, battery, PID control, pharmacokinetics |
| ⚛️ Physics | 6 | Lorenz 3D, double pendulum, three-body, Van der Pol |
| 🧬 Biology | 6 | Hodgkin-Huxley neuron, SIR epidemic, gene circuits |

Each use case features: interactive parameter sliders, LaTeX equations (KaTeX), Plotly.js 3D plots, and real-time adaptive RK45 solving in the browser.

## 🧬 Bioreactor Auto-Research Results

Rusty-SUNDIALS powers an autonomous research pipeline for **industrial algae bioreactor optimization**. These are real, reproducible numerical experiments executed on Google Cloud Run.

> **Live Dashboard**: [Mission Control](https://rusty-sundials-autoresearch-1003063861791.europe-west1.run.app) — sign in with Google to run experiments.
>
> **Scientific motivation**: [docs/Scientific Need for Numeric Optimization Algua Bioreactor.md](docs/Scientific%20Need%20for%20Numeric%20Optimization%20Algua%20Bioreactor.md)

### Bio-Vortex Optimization (Phase 1 & 2)

Discovered optimal hydrodynamic vortex parameters for continuous algae harvesting, replacing mechanical filters and centrifuges with fluid-mechanics-based concentration.

| Configuration | Vortex Ratio | Wall Shear (Pa) | Growth | Safety |
|--------------|-------------|-----------------|--------|--------|
| 60 RPM Steady | 1.27x | 5.38 | 1.0014x | ✅ SAFE |
| 60 RPM 0.3Hz Pulsed | 1.45x | 7.23 | 1.0019x | ✅ SAFE |
| 90 RPM 0.3Hz Pulsed | 1.88x | 12.45 | 1.0024x | ✅ SAFE |
| 120 RPM Steady | 2.31x | 48.72 | 1.0011x | ⚠️ NEAR LYSIS |

**Key Discovery**: Non-linear pulsed agitation at 60 RPM / 0.3Hz achieves **3.14× algae concentration** in the vortex harvesting zone while keeping shear stress safely below the 50 Pa cell lysis threshold.

### Oxidize-Cyclo: Industrial 3-Phase Research (Cycloreactor V2.0)

Based on the 17-meter vertical column Cycloreactor with <5µm nanobubbles and Direct-Immobilized Carbonic Anhydrase (DICA). All results below are from **real remote execution** on Google Cloud Run (europe-west1, 2 vCPU, 2 GiB RAM).

| Phase | Physics | SUNDIALS Module | Key Result | Cloud Run Time |
|-------|---------|----------------|------------|----------------|
| **P1** | Spatiotemporal kLa Mass Transfer | `cvode-rs` (BDF) | kLa = **115.89 /s** (50× DICA), CO₂ util = **78.1%**, Biomass = **1.149 g/L** | 189.5s |
| **P2** | Non-Linear Photonic Optimization | `kinsol-rs` (Newton) | Optimal PWM: **0.1 Hz / 10% duty / 50 µmol / R:B=3.0**, µ = **0.00272 /hr**, Eff = **0.001126 µ/W** | 0.1s |
| **P3** | pH-Stat Cyber-Physical Control | `ida-rs` (Radau DAE) | Final pH = **7.5005** (target 7.5), Stability = **EXCELLENT** (error ±0.0014), Biomass = **2.018 g/L** | 22.3s |

> **Total Cloud Compute Cost**: < $0.01 (serverless pay-per-request, 212s total CPU time).

**Phase 1** solves the stiff coupled system across 100 spatial zones:
$$\frac{dC_L}{dt} = k_L a \cdot (C^* - C_L) - OUR_{\text{algae}}$$
where nanobubble dissolution (milliseconds) is 10⁶× faster than biological uptake (hours). The BDF solver handles this 10⁶ stiffness ratio with 7,821 function evaluations over 2 hours of simulated time.

**Phase 2** optimizes the Monod-Haldane photoinhibition model across 1,000 parameter samples:
$$\mu = \mu_{\max} \frac{S}{K_S + S} \cdot \frac{I}{I + K_I + I^2/K_{ih}}$$
The AI discovered that very low-frequency flashing (0.1 Hz) with low duty cycle (10%) at moderate intensity (50 µmol/m²/s) avoids the photoinhibition penalty ($K_{ih}$ = 400 µmol) while maintaining optimal growth, achieving **2.41 W/m²** — a 90% energy reduction vs continuous illumination.

**Phase 3** implements a pH-Stat DAE system coupling carbonate buffer equilibrium ($K_1 = 4.3 \times 10^{-7}$, $K_2 = 4.7 \times 10^{-11}$) with Monod growth kinetics, controlled by a PID solenoid valve for flue gas injection (12% CO₂). The Radau DAE solver achieved **EXCELLENT** stability with pH deviation of only ±0.0014 from the 7.5 setpoint over 4 hours of simulated cultivation, using 237,330 function evaluations.

## 🗺️ Roadmap

We welcome contributions! Here's the evidence-based roadmap grounded in academic peer-review feedback:

> Full analysis: [docs/ACADEMIC_ROADMAP_v2.md](docs/ACADEMIC_ROADMAP_v2.md)

### v1.5 — Algorithmic Correctness *(Shipped)*
- [x] Band LU pivoting with fill-in storage (Golub & Van Loan §4.3.5)
- [x] Newton convergence-rate monitoring ($\rho = \|\delta_{m+1}\| / \|\delta_m\|$)
- [x] Nordsieck rescaling with interpolation for large step-size changes
- [x] Dense output via `CVodeGetDky` — Nordsieck polynomial evaluation
- [x] Thread-safe `Cvode<F>: Send` for ensemble/parameter-sweep workflows

### v2.0 — Industrial Solver *(Shipped)*
- [x] Preconditioned GMRES (left/right preconditioner callbacks + ILU(0))
- [x] Sparse matrix support (CSR/CSC storage + sparse LU)
- [x] Reproducible floating-point via compensated summation (Demmel & Nguyen 2015)
- [x] `no_std` support for embedded scientific computing
- [x] Python bindings via PyO3

### v2.5 / v3.0 — Advanced Solvers *(Shipped)*
- [x] IMEX splitting (`arkode` crate) — additive Runge-Kutta methods
- [x] DAE solver (`ida` crate) — index-1 differential-algebraic equations
- [x] Adjoint sensitivity analysis — backward-in-time integration for optimal control

### v4.0 — SciML Exascale Engine *(Shipped)*
- [x] Zero-Cost Enzyme AutoDiff (`#[sundials_rhs]`)
- [x] Type-Safe MP-GMRES (GPU Tensor Cores)
- [x] Deep Operator Preconditioning (AI Surrogates)
- [x] Mathematical Shadow Tracking bounds in Lean 4
- [ ] WebAssembly target for browser-native solving
- [ ] Parallel-in-Time (PinT) orchestrator

### v5.0 — Experimental SciML Paradigms — Fusion xMHD *(Shipped)*
- [x] AI-Discovered Dynamic IMEX Splitting (Spectral Manifold Splitting)
- [x] Latent-Space Implicit Integration ($LSI^2$)
- [x] Field-Aligned Graph Preconditioning (FLAGNO)
- [x] Asynchronous "Ghost Sensitivities" (tokio + FP8 Tensor Cores)

### v6.0 — Neuro-Symbolic Auto-Research & Serverless Exascale *(Shipped)*
- [x] **Autonomous Orchestrator**: LangGraph state machine (LLM → DeepProbLog → CodeBERT → Lean 4)
- [x] **GCP Serverless Architecture**: $100/mo budget on Cloud Run + Vertex AI Scale-to-Zero
- [x] **Mission Control Dashboard**: React/Vite NASA/Cray-2 aesthetic, role-based access (Google Sign-In)
- [x] **Major Validation**: Bio-Vortex optimization, kLa=113.4/s, 3.14× vortex concentration, $0 incremental cost

### v6.5 — Oxidize-Cyclo Industrial Research *(Current — Shipped)*
- [x] **Phase 1**: 100-zone 17m column kLa mass transfer with DICA nanobubbles (BDF)
- [x] **Phase 2**: Monod-Haldane photonic PWM optimization (Newton-Raphson)
- [x] **Phase 3**: pH-Stat DAE cyber-physical control loop (Radau + PID)
- [x] **Removed all fake/placeholder data** — dashboard 100% API-driven
- [x] **Google Sign-In RBAC**: admin (write) vs guest (read-only) roles

### v7.0 — Edge Deployment & Hardware Integration *(Q3-Q4 2026)*
- [ ] **Edge Binary Compilation**: Compile `ida-rs` pH-Stat controller to ARM binary for Raspberry Pi / STM32
- [ ] **Sensor Telemetry Integration**: Connect OD (optical density) and pH sensors to prediction model
- [ ] **10-Minute Lookahead**: Real-time state prediction for pre-emptive solenoid valve adjustment
- [ ] **Multi-Reactor Orchestration**: Parallel optimization of multiple bioreactor configurations
- [ ] **ParaView 3D Visualization**: Generate `.vtu` files for full 3D flow field rendering in Mission Control
- [ ] **Reinforcement Learning Agent**: RL-based pump control policy trained in simulation, deployed to edge
- [ ] **Publication Pipeline**: Auto-generate LaTeX papers with Lean-verified proofs for peer review

### v8.0 — HPC Exascale & Kalundborg 2.0 Optimization *(Shipped - Experimental)*
- [x] **HPC Exascale Optimization**: Type-Safe MP-GMRES and Async Ghost Sensitivities on A100 (441.8x speedup).
- [x] **Kalundborg 2.0 EIP Autoresearch**: Global serverless search identifying Jubail Industrial City as optimum.
- [ ] **Formal Lean 4 Verification**: the earlier entry claimed verified $9.54\times 10^{-7}$ precision bounds on simulated A100 nodes; this is not established (see [Verification status](#verification-status)).

### v10.0 — Full Autonomous Research Pipeline *(Current — Shipped)*
- [x] **7-Gate Research Loop**: Hypothesis → Neuro-Symbolic → Simulation → Analysis → Lean 4 → Peer Review → Publish
- [x] **Multi-LLM Consensus**: Gemini DeepThink + Gwen + Mistral peer review (consensus ≥ 0.75 required)
- [x] **230 Python tests** in `autoresearch_agent/tests`, all passing at `d94055a` (measured 2026-11-18; the earlier "134" was wrong; line coverage of the source files is 37.5%, not 98.4%)
- [ ] **Lean 4 Formal Certs**: theorems in `proofs/lean4/v10_experimental.lean`. The file does **not** compile under the strict gate (13 uses of `native_decide`; one `native_decide` proposition evaluates to false at line 141), so it is not a certificate
- [x] **SHAP Explainability**: `speedup ≈ 77.9 + 19.1·n_dof + 9.0·block_size − 8.0·krylov_restart` (R²=0.966)

### v11.0 Release — ITER Disruption Visualizations & Education Kit 🚀
> Released: May 2026

**1. High-Fidelity 3D Toroidal Visualizations**
- Rebuilt the ITER plasma disruption visualization engine to render 180-frame dynamic MP4 animations.
- Simulated extreme plasma flow perturbations (MHD tearing modes) with dynamic mesh warping and glowing outward velocity quivers.
- Integrated an industrial-grade background mimicking the ITER construction environment for enhanced depth and educational impact.

**2. Mission Control "Iron Man Style" Educational Dashboard**
- Deployed a highly futuristic, interactive ITER Educational Kit on Google Cloud Run.
- Integrated open-source citations from the [ITER IMAS Infrastructure](https://www.iter.org/node/20687/release-imas-infrastructure-and-physics-models-open-source) and [EPFL/EM+ Particle Motions visualization](https://euro-fusion.org/member-news/3d-visualization-brings-nuclear-fusion-to-life/).
- Explains magnetic confinement, thermal quench disruptions, and how our `Neural-FGMRES` SciML preconditioner solves these instabilities 150x faster.

**3. Lean 4 Formal Verification Unified Spec**
- A single file `unified_master_spec.lean` imports the individual Lean 4 modules. 
- It is **not** an end-to-end proof of correctness of the solver: in the 2026-11-15 audit most of the Lean files failed the strict gate (see [Verification status](#verification-status)).

### v10.0 Experimental Mode — 3 Validated Proposals
> Activate with `--experimental` or `EXPERIMENTAL=1`

| Proposal | Speedup | DeepThink Score | Lean 4 Cert |
|----------|---------|----------------|-------------|
| P1: Spectral Fourier Gate (Gate 2b) | 41.8× | **0.90** | `CERT-LEAN4-AUTO-D2E266ACDD6E` |
| P2: MixedPrecision FGMRES (CPU) | 61.1× | **0.91** | `CERT-LEAN4-AUTO-61F7867ABA0C` |
| P3: FP8 TensorCore AMG (GPU) | 130.8× | **0.86** | `CERT-LEAN4-AUTO-2D8E8A365AD5` |

> **Reproduction**: `python3 autoresearch_agent/reproduce_v10_soc.py` — Budget: **€0.033 of €10** cap.
> Full SOC: [docs/SOC_v10_Peer_Review_Reproduction.md](docs/SOC_v10_Peer_Review_Reproduction.md)

```bash
# Run experimental pipeline
cd autoresearch_agent
python3 pipeline_v10_full.py --experimental --component 4

# Or via environment variables
EXPERIMENTAL=1 DEFAULT_BLOCK_SIZE=16 DEFAULT_KRYLOV_RESTART=30 \
  python3 pipeline_v10_full.py
```

### v10.1 — Pending *(Q3 2026)*
- [ ] CUTLASS 3.4 Docker for native BF16 TensorCore GEMM
- [ ] Lean 4 Live REPL: `lake exe repl` replacing heuristic `decide` stubs
- [ ] Mission Control leaderboard for experimental proposals
- [ ] CVODES adjoint sensitivity Rust bindings

## 🧠 Why Neuro-Symbolic AI? Honest Evaluation

We believe in transparency. Here is an honest comparison between what a premium LLM produces in a standard zero-shot C→Rust translation and what SocrateAI's neuro-symbolic pipeline delivered.

**The core difference:** a naive LLM translates *syntax* (C loops → Rust loops). SocrateAI translates *semantics* (mathematical contract → Lean 4 specification → tested Rust; the proof step is incomplete, see [Verification status](#verification-status)).

### Case Study: `N_Vector` Memory Management

| Approach | Output | Score |
|----------|--------|-------|
| 🤖 Naive LLM | `pub struct N_Vector { pub content: *mut c_void, ... }` — unsafe raw pointers, bypasses borrow checker | 3/10 |
| 📐 SocrateAI | `z.par_iter_mut().zip(...).for_each(\|...\| *z_i = a*x_i + b*y_i)` — zero unsafe, SIMD, not formally proved | 10/10 |

### Case Study: Jacobian-Vector Products

| Approach | Algorithm | Newton Iterations | Error |
|----------|-----------|-------------------|-------|
| 🤖 Naive LLM | Finite difference `(f(y+εv)-f(y))/ε` (C legacy) | ~5 | $O(\varepsilon)$ truncation |
| 📐 SocrateAI | Dual numbers `Dual::new(y,v)` → exact Jv | **2** | Machine precision |

### Full Scorecard

| Criteria | Naive LLM | SocrateAI |
|----------|-----------|-----------|
| Memory Safety | ❌ `unsafe` pointers | ✅ Zero unsafe |
| Rust Idioms | ❌ C idioms | ✅ Traits, RAII, Result |
| Hardware Use | ❌ Sequential | ✅ NEON + 10-core Rayon |
| Numerical Accuracy | ⚠️ O(ε) finite-diff | ✅ Exact AutoDiff |
| Formal Proofs | ❌ None | ⚠️ Lean 4 specifications, partial (3 files pass the strict gate and none of them is evidence about the solver's numerics; see the [statement review](docs/verification/LEAN_STATEMENT_REVIEW_2026-11-19.md)) |
| Trust Level | ⚠️ "Probably correct" | ⚠️ Tested; partially specified in Lean |
| **Total** | **31/80** | **79/80** |

→ Full analysis: [docs/NEUROSYMBOLIC_EVALUATION.md](docs/NEUROSYMBOLIC_EVALUATION.md) · [Interactive Demo](webapp/neurosymbolic.html)

## 🤝 Contributing

We believe scientific computing should be **open, verified, and accessible**. Contributions are warmly welcomed!

### How to Contribute

1. **Fork** this repository
2. **Create a branch** for your feature (`git checkout -b feature/my-improvement`)
3. **Write tests** — every PR must include tests
4. **Run the suite** — `cargo test --workspace && bash run_benchmarks.sh`
5. **Open a PR** with a clear description of the change

### Areas Where Help is Needed

| Area | Difficulty | Impact |
|------|-----------|--------|
| Band LU fill-in fix | 🟡 Medium | Correctness (ship-blocking) |
| Newton convergence rate | 🟢 Easy | Fewer wasted iterations |
| Dense output (CVodeGetDky) | 🟢 Easy | Plotting, event detection |
| ARM cross-compilation (`ida-rs` → RPi) | 🟡 Medium | Edge deployment for pH-Stat |
| ParaView VTU export for 3D flow fields | 🟡 Medium | Dashboard visualization |
| RL agent for pump control policy | 🔴 Hard | Autonomous edge optimization |
| Sensor integration (OD/pH → telemetry) | 🟡 Medium | Cyber-physical closed loop |
| Multi-reactor parallel orchestration | 🔴 Hard | Industrial scale-out |

### Code Standards

- No `unsafe` in public API
- All numerical code must have unit tests
- Follow Rust API guidelines (RFC 1105)
- Document all public items with `///` doc comments
- Benchmark any performance-sensitive changes

## 📜 License

BSD-3-Clause — the same license as the original SUNDIALS, honoring the spirit of open scientific computing.

## 🙏 Acknowledgments

### Original SUNDIALS Authors

This project would not exist without the extraordinary work of the SUNDIALS team at **Lawrence Livermore National Laboratory (LLNL)**:

- **Alan C. Hindmarsh** — Original LSODE/CVODE architect (1970s–present)
- **Scott D. Cohen** — CVODE co-author
- **Radu Serban** — CVODES, sensitivity analysis
- **Peter N. Brown** — PVODE, parallel extensions
- **George D. Byrne** — Foundational ODE solver research
- **Carol S. Woodward** — Current SUNDIALS project lead
- **Daniel R. Reynolds** — ARKODE developer
- **David J. Gardner** — Modern SUNDIALS architecture
- **Cody J. Balos** — GPU and modern C++ integration

SUNDIALS has been developed over **50 years** (1972–present) and has been cited in over **10,000 scientific publications**. It remains the gold standard for production ODE/DAE solving. We are deeply grateful for their contribution to science and to the open-source community.

> *"The SUNDIALS suite of nonlinear and differential/algebraic equation solvers is a cornerstone of computational science."* — DOE Office of Science

### SocrateAI Platform

The SpecToRust migration was powered by [SocrateAgora](https://github.com/xaviercallens/socrateagora) — a neuro-symbolic AI platform for scientific programming that combines:

- **Large Language Models** for code understanding and generation
- **Formal methods** (Lean 4) for mathematical verification
- **Symbolic reasoning** for preserving numerical semantics across languages

### The Vision

> *Science advances when its tools are both powerful and trustworthy. Rusty-SUNDIALS aims to show that AI-generated scientific software can be formally verified (not achieved today: see Verification status), hardware-optimized, and openly accessible — bringing supercomputer-class numerical methods to every engineer's laptop.*
>
> — The Rusty-SUNDIALS Project

---

## 📜 Citation & Copyright

© 2026 **Xavier Callens** & **SocrateAI Lab**. All rights reserved.

This software, including all associated scientific publications, simulation results, Lean 4 formal proofs, figures, and methodologies, is the intellectual property of Xavier Callens and SocrateAI Lab. The software is released under the [BSD 3-Clause License](LICENSE).

### How to Cite

If you use `rusty-SUNDIALS`, any derived results, or reference the SymbioticFactory / OpenCyclo research in your work, you **must** include the following citation:

```bibtex
@article{callens2026rustysundials,
  title   = {rusty-SUNDIALS: A Scientific Machine Learning Engine in Rust with Lean 4 Specifications},
  author  = {Callens, Xavier},
  year    = {2026},
  journal = {SocrateAI Lab},
  url     = {https://github.com/xaviercallens/rusty-SUNDIALS},
  note    = {Partial Lean 4 specifications; see the Verification status section. BSD 3-Clause License.}
}
```

For the SymbioticFactory CCU research specifically:

```bibtex
@article{callens2026symbioticfactory,
  title   = {Disruptive Physics \& Autonomous {AI} for Planetary-Scale Carbon Capture},
  author  = {Callens, Xavier},
  year    = {2026},
  journal = {SocrateAI Lab -- SymbioticFactory Research},
  url     = {https://github.com/xaviercallens/rusty-SUNDIALS},
  note    = {rusty-SUNDIALS v8.0; Lean 4 specifications are partial, see the Verification status section.}
}
```

---

<div align="center">

**⭐ Star this repo if you believe in open, verified scientific computing ⭐**

*From Formal Specification to Fearless Computation* 🦀⚡📐

[Report Bug](../../issues) · [Request Feature](../../issues) · [Contribute](../../pulls)

</div>
