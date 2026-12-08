# Оптимизация скорости NURBS-библиотеки — evidence

Дата: 2026-12-08. Цель: снизить стоимость горячих путей библиотеки без
изменения наблюдаемых значений (bit-identical результаты).

## Партия 1: point-only evaluation fast paths (`nurbs-geometry`)

### Что изменено

- `curve/basis.rs`: новый `stack_basis_point_validated` +
  `StackBasisPoint` — считает только значения базиса в активном окне, без
  рекурсий производных и continuity-метаданных.
- `curve.rs`: `Curve::evaluate_stack_point_validated` — идентичный порядок
  накопления точки (compensated sum, вычитание активного origin), но без
  производных/финитных проверок лишних величин.
- `surface.rs`: `Surface::evaluate_point_validated_with` — point-only
  fast path с тем же порядком гомогенного накопления.
- `curve/evaluator.rs`, `surface/evaluator.rs`: `CurveSampler::point2/point3`
  и `SurfaceSampler/SurfaceRefSampler::point` теперь идут по fast path;
  полные `evaluate*` остаются для derivative/curvature потребителей.
- Bit-identical гарантия: `surface/numeric_tests.rs`
  `point_only_surface_path_is_bit_identical_to_full_evaluation` (сравнение
  `f64::to_bits` на случайных сетках и степенях), существующие bit-exact
  тесты `curve_sampler_is_bit_exact_with_curve_evaluate_and_full_width_cox_de_boor`
  продолжают проходить.

### Замер (`cargo bench --locked -p nurbs-geometry --bench evaluation`)

4096 сэмплов, медиана 7 раундов, релизный профиль:

| Путь | Время | Пропускная способность | Ускорение |
| --- | ---: | ---: | ---: |
| Surface `point` (fast path) | 301,0 µs | 13,6 Msample/s | — |
| Surface `evaluate` (full jet) | 745,9 µs | 5,5 Msample/s | **2,48×** |
| Curve `point3` (fast path) | 201,8 µs | 20,3 Msample/s | — |
| Curve `evaluate` (full jet) | 631,2 µs | 6,5 Msample/s | **3,13×** |

Лог: `bench-evaluation-baseline.log`.

### Проверка корректности

- `cargo test --locked -p nurbs-geometry --lib`: **59 passed**.
- `cargo test --locked -p nurbs-geometry --tests` (default и
  `--features codec`): все наборы passed (59 + 22 + 7 + 5 + 7 + 5 + 16 + 3 …).
- `cargo check --locked -p nurbs-foundation -p nurbs-core`: успешно
  (зависимые крейты собираются).
- Результаты bit-identical: fast path сравнивается с полным вычислением
  по битам, а не по допуску.

### Воспроизведение

```bash
cargo bench --locked -p nurbs-geometry --bench evaluation
cargo test  --locked -p nurbs-geometry --lib
cargo test  --locked -p nurbs-geometry --tests --features codec
```
