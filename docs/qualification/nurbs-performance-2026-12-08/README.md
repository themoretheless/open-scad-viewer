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

## Партия 2: span-located stack basis для cached evaluator (`nurbs-geometry`)

### Что изменено

- `curve/basis.rs`: общая `basis_window`-рекурсия вынесена из
  `stack_basis_validated`; добавлен `stack_basis_at_span_validated` — базис
  в активном окне для **уже найденного** span, без бинарного поиска по
  узлам и без широковещательных `LocalBasis`-аллокаций `basis_funs_ders`.
- `surface/evaluator.rs`: `SurfaceEvaluator::evaluate` переведён с
  `basis_funs_ders` (+2 `continuity_meta` скана) на
  `stack_basis_at_span_validated`; подсказки span (`find_span_hinted`)
  сохранены, непрерывность/сторона берутся из того же результата.
- `surface/numeric_tests.rs`: новый randomized-тест
  `cached_evaluator_matches_direct_evaluation_on_random_surfaces` —
  point/du/dv/duu/duv/dvv/normal/curvature/status/sides против
  `Surface::evaluate` на случайных рациональных патчах степеней (1,1),
  (2,3), (3,2) с повторными внутренними узлами (допуск 1e-12
  относительный; статус/стороны сравниваются точно).

### Замер (`cargo bench --locked -p nurbs-core --bench surface_evaluation`)

| Метрика (ns/оценка, 4096 точек) | До | После |
| --- | ---: | ---: |
| evaluator, monotone | 1079,3 | **503,8** |
| evaluator, scattered | 1006,0 | **482,5** |
| sampler, monotone | 321,9 | 197,5 |
| sampler, scattered | 260,0 | 195,4 |
| evaluator/sampler (меньше = лучше) | 0,30× (3,3× медленнее) | **0,39–0,41×** (~2,4–2,5× медленнее) |

Относительный throughput evaluator вырос примерно на 30–40 % (по отношению
к неизменному sampler-пути; абсолютные числа зависят от загрузки хоста).
Лог: `bench-surface-evaluation-evaluator.log`.

### Проверка корректности

- `cargo test --locked -p nurbs-geometry --lib`: **62 passed** (включая
  randomized evaluator-vs-direct тест и прежние bit-identical тесты).
- `cargo test --locked -p nurbs-geometry --tests --features codec`: все
  наборы passed (22+7+5+7+5+16+3+25).
- Тесты tessellation в `nurbs-core` (`surface_tessellation`,
  `tessellation_shading`, `shared_tessellation`, `progress_cancellation`,
  `excessive_public_kernel_contracts`) — passed.

## Партия 3 (negative result): heap-приоритет в adaptive tessellation

Цель: убрать O(N)-скан `grid.iter().max_by(error)` в цикле измельчения
`surface_tessellation`. Реализован max-heap по (error, index) с
lazy-удалением и in-place split (без перестройки сетки).

Результат: **регрессия** — на fixture `kernels` (sheet, tol 1e-3,
max_cells=100000) время 1,40 s → 3,52 s при идентичном результате
(cells=99836, triangles=99840, error=0.00944, reason=WorkLimit).
Причина: мёртвые родительские ячейки накапливаются, и выбор полосы
(`filter(domain[axis] == d)` ) начинает сканировать всю историю; выигрыш
от heap меньше стоимости лишних проходов. Изменение **откатано**.

Профилирование показало реальное узкое место: `surface_distance::enclosure`
≈ **9,6 µs/ячейка** при полной стоимости `measure` ≈ 10,8 µs/ячейка
(≈ 89–95 % бюджета tessellation). Сканы/перестройка сетки на этом фоне
вторичны — оптимизировать нужно restriction/enclosure (interval blossom),
а не порядок выбора. Заложено в основу следующих партий.
