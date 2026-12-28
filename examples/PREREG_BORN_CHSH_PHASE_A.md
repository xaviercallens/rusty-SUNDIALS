# PREREG_BORN_CHSH_PHASE_A.md — FIGÉ

- **Horodatage de gel** : 28 décembre 2026, 08h50 CET.
- **Objet** : Validation croisée indépendante Rust (`rusty-SUNDIALS` / Veridials provenance) ↔ Python des prédictions P1, P3 et des 4 témoins négatifs (N1–N4) associés à `BornCHSH.lean` (SocrateAI-Scientific-FrustratedMatter PR #12, Lean 4.26.0 + Mathlib `v4.26.0`, SHA-256 `9823ec8867ae59e960344120673abd06eb42a4b1619aa239e5817d5b4e2dda55`).
- **Tier visé** : `[X]` numérique flottant f64 avec provenance déterministe `sundials-provenance` (les bornes certifiées sur `ℝ` sont dans `BornCHSH.lean`, en attente de vérification indépendante Claude Code).

## Témoins négatifs obligatoires (tous doivent passer à 0 exception)
| ID | Cas négatif | Paramètres | Prédiction figée exacte | Critère d'échec |
|---|---|---|---|---|
| N1 | Sans frustration ($\Phi = 0$) | $w \in \{0.2, 1/3, 1.0\}$, $\Phi = 0$, $\delta = 0$ | $S^B = S^C = 3 + w$ (avantage $= 0$) | $|S^B - S^C| > 10^{-10}$ |
| N2 | Arbre ouvert ($w_4 = 0$) | $w = 0$, $\Phi \in \{0, \pi/2, \pi\}$, $\delta = 0$ | $S^B = S^C = 3$ (avantage $= 0$) | $|S^B - 3| > 10^{-10}$ |
| N3 | Plancher saturé ($\delta = 1$) | $w = 1/3$, $\Phi = \pi$, $\delta = 1$ | $\eta(u_0, v_0) = \eta(u_0, v_1) = 0 \implies S^B \le 4/3 < 8/3 - 1/6$ | $S^B > 4/3 + 10^{-8}$ |
| N4 | Sous-seuil classique ($\Phi = \pi$) | $w = 0.25 < 1/3$, $\Phi = \pi$, $\delta = 0$ | $S^B = S^C = 2.75$ (avantage $= 0$) | $S^B - 2.75 > 10^{-10}$ |

## Critères de validation croisée Rust ↔ Python
- Concordance : $|S_{\text{Rust}} - S_{\text{Python}}| \le 10^{-8}$ sur tous les points (témoins négatifs N1–N4, balayage P1 à $\Phi = \pi/2$, et plancher symplectique P3 pour $\delta \in \{0.0, 0.2, 0.4, 0.6, 1.0\}$).
- Certificat Lean 4 : $S_{\max}(1/3, \delta) \le 8/3 - \delta^4 / 6 + 10^{-9}$ sur 100 % des essais.
