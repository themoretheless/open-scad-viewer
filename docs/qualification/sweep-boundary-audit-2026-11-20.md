# Sweep boundary audit, 2026-11-20

The focused replay used the released Rust/WASM from `0d9586c10`
(`c6190d70c800ea78c41fa6d94bd94e8775b773b601911167a4d8b3137dfc24f2`).
It retained the existing per-pair and total budgets.

| Original fixture | Saved boundary | Global decision |
| --- | --- | --- |
| Oblique, linear-scale RMF hollow | Wall estimate available | 14 unresolved pairs |
| Quadratic Frenet hollow | Complete bound unavailable, legacy cap region unproved | 95 unresolved pairs before the 100,000-cell limit |
| Quadratic planar RMF hollow | Complete bound unavailable, legacy cap region unproved | 95 unresolved pairs before the 100,000-cell limit |
| Open spatial hollow miter | No constructor bound reported in this fixture | 40 unresolved pairs |
| Affine oblique hollow miter | No constructor bound reported in this fixture | 4 unresolved pairs |
| Closed frame/guide/affine hollow miter | Construction-level continuous flag false | Certified |
| Open straight hollow miter | Construction-level continuous flag false | Certified |
| Open spatial miter with constructor correction | Construction-level continuous flag false | Certified |
| Closed planar hollow miter | Construction-level continuous flag false | Certified |

The same three progressive hollow inputs were replayed through Rust automatic
annular caps at the original 0.01 mm tolerance. Exact cap ownership selected
the radial decomposition. All three retained bodies passed independent global
Solid verification with the original contact budgets.

| Input | Faces | Complete boundary upper bound, mm |
| --- | ---: | ---: |
| Oblique, linear-scale RMF hollow | 16 | 4.322836229190338e-14 |
| Quadratic Frenet hollow | 72 | 0.004843575591345939 |
| Quadratic planar RMF hollow | 72 | 0.004723979149398446 |

The automatic mode keeps the original profiles, path and laws. It changes the
retained cap decomposition. For the uncorrected spatial hollow miter, direct
automatic annular filling also proves the original source, retains 32 faces
and independently passes the global audit. Its full error upper bound is
3.119365559488043e-13 mm.

For the affine oblique case, explicit annular filling of the unplaced native
body followed by the authored shear produced a 16-face retained body. Its
independent global audit classified every pair within the original budget.
Constructor-owned affine replay using the original two planar caps refused with
`affine-solid-geometry-unproved`.

All five source scenarios have a certified retained construction through
existing Rust paths. All five legacy STEP bodies still refuse. The annular
alternatives change cap decomposition and require their own retained-body audit.

The miter body certificates are separate from the legacy construction flags.

| Input | Native whole-boundary upper bound, mm | Correspondence |
| --- | ---: | --- |
| Closed frame/guide/affine hollow miter | 5.128443467682534 | Native closed boundary certificate, budget 10 mm |
| Open straight hollow miter | 9.862880429928478e-15 | Exact saved-model identity after direct original-source replay |
| Open spatial miter with constructor correction | 7.489672721787859e-13 | Exact saved-model identity with the original correction settings |
| Closed planar hollow miter | 3.924870008830837e-14 | Exact saved-model identity after direct original-source replay |

The last three bounds are numerical certificates without an invented modeling
tolerance. The legacy constructor report continues to describe its own path.

The current native complete-boundary path includes exact active UV trims,
periodic wraps, and geometric interior knot checks. The explicit trim lift
is now checked even when the pcurve is already a full linear natural side.
The fast path remains available for untrimmed coedges.

Native Rust qualification passed 207 contact tests and three additional
constructor regressions. The regression for automatic cap selection proves
both the complete boundary and every global contact for the oblique RMF and
the two quadratic hollow inputs. The periodic shell and interior-knot
regressions remain green.
