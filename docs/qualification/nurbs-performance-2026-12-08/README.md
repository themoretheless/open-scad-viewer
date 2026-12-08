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

## Партия 4: per-span Bernstein cache для enclosure (adaptive tessellation)

### Диагноз (из партии 3)

`measure` ячейки в `surface_tessellation` стоит ≈ 10,8 µs, из них
`surface_distance::enclosure` ≈ 9,6–11,5 µs (≈ 89–95 %). Enclosure для каждой
ячейки заново выводит blossom-коэффициенты из B-spline-базиса
(`restricted_controls` → `interpolation_plan`/`interpolate_planned`,
≈ 32 интерполяции на ячейку). Активные p+1 контролей span'а — **не**
Bernstein-коэффициенты (это верно только для clamped-at-both-ends span'ов);
попытка всегда использовать `bezier_restriction` напрямую оказалась
неконсервативной (тест `partial_span_bezier_restriction...`: точка 0.0324 вне
границ [0.03295, ...]) — эксперимент откатан, гейт `is_complete_span`
сохранён.

### Решение

`nurbs_foundation::distance::surface_distance::SpanEnclosureCache`:

- на каждый исходный span один раз строится **гомогенный Bernstein-нет**
  (blossom по концам span'а, интервальная арифметика поверх исходных
  коэффициентов);
- любой под-прямоугольник затем получается двумя выпуклыми de Casteljau
  подразбиениями этого кэша (`bezier_restriction::restrict`) вместо 32
  интерполяций — примерно вдвое меньше интервальных операций на запрос;
- область/веса/hull/origin хранятся рядом с нетом; повторный запрос того же
  прямоугольника даёт побитово те же границы (тест на reuse).

Корректность: Bernstein-нет строится с интервальным расширением (superset
истинных коэффициентов), подразбиение монотонно по включению, дегомогенизация
и `hull`-пересечение консервативны. Добавлен постоянный тест
`crates/nurbs-foundation/tests/span_enclosure_cache.rs`: плотные сэмплы на
каждом span'е (степени 1–3, clamped и non-clamped) обязаны лежать в границах;
повторный запрос побитово стабилен; согласованность с reference enclosure на
границах span'а.

`surface_tessellation` создаёт один `SpanEnclosureCache` на вызов и использует
его в `measure` (первичная сетка и все подразбиения).

### Замер

| Метрика | До | После | Ускорение |
| --- | ---: | ---: | ---: |
| `enclosure` на запрос (paired microbench, span 3) | 10,40 µs | **5,42 µs** | **1,92×** |
| `enclosure` на запрос (span 4) | 10,42 µs | **5,33 µs** | **1,96×** |
| adaptive tessellation 1e-3 (kernel bench) | 1 165 468 µs | **735 786 µs** | **1,58×** (37 % меньше) |

curve/curve, surface/surface и LOD-лестница в пределах шума (±15 %).
Логи: `bench-kernels-span-cache.log`, `bench-kernels-baseline.log`.

Также помечены `#[inline]` горячие операции `Interval` в
`nurbs-numerics/src/distance_bounds.rs` (кросс-крейтовые вызовы `add/sub/mul/
div/intersect/new`); на текущих фикстурах изолированного выигрыша не
зафиксировано (шум ±20 %), изменение нейтрально и оставлено для потребителей
интервальной арифметики.

### Проверка

- `cargo test -p nurbs-foundation --tests`: 12 наборов ok, 0 failed
  (включая новый `span_enclosure_cache`).
- `cargo test -p nurbs-core` для `surface_tessellation`, `tessellation_shading`,
  `shared_tessellation`, `progress_cancellation`,
  `excessive_public_kernel_contracts` — все passed; distance-наборы
  (`curve_distance_law`, `curve_pair_distance`, `curve_surface_distance`,
  `curve_tessellation`, `excessive_distance_trim_ray_contracts`,
  `surface_distance_queries`) — все passed.
- `cargo test -p nurbs-numerics --tests` — passed.

### Воспроизведение

```bash
cargo bench --locked -p nurbs-core --bench kernels
cargo test  --locked -p nurbs-foundation --test span_enclosure_cache
```

## Партия 5: point-only corners в adaptive tessellation

### Что изменено

`surface_tessellation::measure` раньше вычислял 4 угла ячейки через
`Surface::evaluate_validated` — полный jet (производные, нормаль, кривизны)
плюс повторная валидация поверхности на каждый угол. Углам нужна только
позиция. Теперь тесселляция один раз создаёт
`SurfaceRefSampler` (валидация один раз, домен/scale кэшированы) и берёт
`sampler.point(u, v)` — point-only fast path, побитово совпадающий с
`evaluate(...).point` (это гарантируют bit-exact тесты `nurbs-geometry`).

### Замер (`cargo bench --locked -p nurbs-core --bench kernels`)

| Метрика | Baseline | После партии 4 (span cache) | После партии 5 |
| --- | ---: | ---: | ---: |
| adaptive tessellation 1e-3 | 1 165 468 µs | 735 786 µs | **702 509 µs** |
| Итого к baseline | — | 1,58× | **1,66×** |
| Накопленный шаг партии 5 | — | — | 1,05× |

Лог: `bench-kernels-point-corners.log`.

### Проверка

- `surface_tessellation` (4), `tessellation_shading` (4),
  `shared_tessellation` (3), `viewer_lod` (8), `progress_cancellation` (5),
  `excessive_public_kernel_contracts` — все passed.

### Профиль LOD-лестницы (диагностика)

`tessellate_lods` на fixture kernels: суммарно 9,46 ms, из которых
`tessellate(tol=0.5)` ≈ 0,21 ms (28 ячеек), `tessellate(tol=0.1)` ≈ 6,02 ms
(1148 ячеек); остаток ≈ 3,2 ms — сборка/сшивка уровней
(`tessellation/watertight.rs`), а не сами поверхности. Это оценка
следующих партий: оптимизировать stitching между уровнями, а не tessellate.

### Следующее (план)

1. Per-cell гомогенные Bernstein-неты для refine-шагов: при split полосы
   дочерние ячейки получать подразбиением нета родителя (одна ось, ~4 split'а
   вместо ~8 restrict-эквивалентов) — ожидаемо ≈1,3–1,4× на tessellation;
   память ограничить через `Control::memory` и fallback на текущий путь при
   превышении бюджета.
2. Stitching LOD (~3,2 ms) — профилировать `watertight.rs`.
3. curve/curve (1,5–2,7 ms) и surface/surface (6,3–9,3 ms) — профилировать
   Bernstein-исключение/rectilinear reduction.

## Партия 6: span-located basis для `CurveEvaluator`

### Что изменено

`CurveEvaluator::evaluate` (mutable, с кэшем span-подсказки) использовал
`basis_funs_ders`: полная 26×26 матрица de Boor (`~5.4 KB` обнуления) и три
`Vec`-аллокации на каждый вызов. Заменено на `stack_basis_at_span_validated`
(активное окно p+1: basis/d1/d2 + continuity-метаданные из того же
результата); арифметика накопления (`CompensatedSum`, origin-subtraction)
сохранена, подсказки span по-прежнему работают.

### Замер (`cargo bench --locked -p nurbs-geometry --bench evaluation`)

| Метрика (4096 вызовов) | До | После | Ускорение |
| --- | ---: | ---: | ---: |
| `CurveEvaluator::evaluate` | 1089,4 µs (266 нс/вызов) | **603,5 µs (147 нс/вызов)** | **1,80×** |
| `SurfaceEvaluator::evaluate` (контроль) | 2106,9 µs | 1956,4 µs | шум |

Логи: `bench-evaluation-evaluators-before.log`,
`bench-evaluation-evaluators-after.log`.

### Проверка

- `cargo test -p nurbs-geometry --lib`: **62 passed** (включая
  `evaluator_matches_evaluate` — точки/производные/continuity/status
  сравниваются с `Curve::evaluate`; допуски 1e-9/1e-6/1e-4 не менялись).
- `cargo test -p nurbs-geometry --tests --features codec`: 9 наборов ok
  (62+22+7+5+7+5+16+3+25), 0 failed.
- `cargo check -p nurbs-core -p nurbs-foundation`: без ошибок.

## Партия 7: один span-net для Taylor-оценки ячейки (watertight LOD)

### Диагноз

`shared_tessellation::taylor_cell` на каждую ячейку вызывал
`surface_measure::jets::calculate` **пять раз**: interior-jet (кривизна) и
четыре вызова с `Some(corner)` для точных угловых образов. Каждый вызов
заново строил `original_span_net` и десять производных сетей (клонирование +
`difference`). Это доминировало в LOD: `tessellate_lods` 9,46 ms, из них
уровень tolerance=0,1 (shared grid segments=8, 128 ячеек) ≈ 7 ms.

### Решение

- `analysis/surface_measure/jets.rs`: `calculate_partial_up_to` разделён на
  построение сети и `jets_from_net`; добавлен
  `calculate_with_corner_images(s, span, domain)` — из **одной** исходной
  span-сети возвращает interior jets и 4 точных угловых образа. Угловой образ
  — это просто гомогенный коэффициент в конце сети по каждой оси
  (Bernstein-эндпойнт), дегомогенизация без origin-сдвига (сеть абсолютная;
  поймано тестом: patch со сдвигом по x давал displacement=2).
- `tessellation/shared_tessellation.rs`: `taylor_cell` использует новый
  helper; пять построений сети → одно. Семантика выпуклых оценок не менялась
  (та же min(box-bound, curvature+displacement)).

### Замер (`cargo bench --locked -p nurbs-core --bench kernels`)

| Метрика | До | После | Ускорение |
| --- | ---: | ---: | ---: |
| watertight LOD ladder | 9 514 µs | **3 148 µs** | **3,02×** |
| adaptive tessellation 1e-3 | 702 509 µs | 659 983 µs | 1,06× (шум/побочный) |

Лог: `bench-kernels-taylor-one-net.log`.

### Проверка

- `shared_tessellation` (3), `viewer_lod` (8), `surface_tessellation` (4),
  `tessellation_shading` (4), `progress_cancellation` (5) — все passed,
  включая flat-parallelogram точность (`error_upper <= 1e-12`) и twisted
  saddle refusal.
- `cargo test -p nurbs-core --lib -- surface_measure`: 10 passed.

## Партия 8: per-span кэш границ в shared tessellation (LOD)

### Что изменено

- `nurbs-foundation`: `SpanEnclosureCache::rectangle_enclosure(domain)` —
  те же контракты, что у публичного `rectangle_bounds` (валидация домена,
  union по всем перекрывающимся исходным span'ам), но конверсия каждого span'а
  в Bernstein-нет переиспользуется из кэша.
- `tessellation/shared_tessellation.rs`: на каждый патч создаётся один
  `SpanEnclosureCache`; `append_cell_triangles` берёт границы ячейки через
  кэш вместо `surface_distance::rectangle_bounds` (это убирает повторную
  валидацию поверхности и повторный blossom на каждую из
  `segments²` ячеек каждого LOD-уровня).

### Замеры (paired microbench, 64 ячейки 8×8, 5 раундов)

| Метрика | До (`rectangle_bounds`) | После (`rectangle_enclosure`) | Ускорение |
| --- | ---: | ---: | ---: |
| границы ячейки | 13,2–13,6 µs | **5,1–5,6 µs** | **2,36–2,57×** |

End-to-end kernels (3 повторных прогона, медиана):

| Метрика | Значение |
| --- | ---: |
| adaptive tessellation 1e-3 | 661 049 µs (655 772–675 894) |
| watertight LOD ladder | 2 621 µs (2 397–2 621) |

Абсолютные значения kernels заметно шумят из-за параллельных сборок/бенчей
соседней сессии (±20–40 % между прогонами); для решения использован paired
microbench. Логи: `bench-kernels-lod-span-cache.log`,
`bench-kernels-repeat-post-round5.log`.

### Проверка

- `cargo test -p nurbs-foundation --tests`: 12 наборов ok, 0 failed; в
  `span_enclosure_cache` добавлен тест `cached_rectangle_enclosure_covers_cells_across_knot_spans`
  (ячейки, пересекающие внутренние узлы 0.3/0.7; плотные сэмплы внутри
  границ; bit-stable reuse; отказ вне natural domain).
- `shared_tessellation` (3), `viewer_lod` (8), `surface_tessellation` (4),
  `tessellation_shading` (4) — все passed.

## Партия 9: allocation-free split в SS-подразбиении

### Диагноз

Профиль `intersect_surface_surface_report` на kernels-fixture (два 5×5
бикубических листа, boxes_visited=8192): hot-costs одной итерации
подразбиения — `split_grid_u/v` 711 нс, `grids_excluded_ss` 130 нс,
`clone` сетки 79 нс, `trim` 32 мкс (только начальные 16 пар). Внутри
`split_homogeneous` на **каждый уровень** de Casteljau выделялся новый `Vec`
(`windows(2).map(..).collect()`), т.е. ~6 аллокаций на строку сетки.

### Решение

`intersection/context.rs::split_homogeneous`: de Casteljau выполняется
**in-place** в ограниченном стековом буфере `[[f64;4]; 27]`; остаются только
две выходные аллокации на строку. Арифметика (попарные средние, порядок
обхода, обращение right) сохранена **побитово** — постоянный тест
`in_place_split_is_bit_identical_to_level_rebuild` (длины 2..=27, случайные
гомогенные строки). Первая версия содержала ошибку индекса right
(`d[len]` вместо `d[len-1]`) — тест поймал до коммита; исправлено.

### Замеры

| Метрика | До | После | Ускорение |
| --- | ---: | ---: | ---: |
| `split_grid_u` (4×4 сетка) | 711 нс | **219 нс** | 3,25× |
| `surface/surface intersection` (probe, 4 прогона) | 6,2–7,0 ms | **4,06–4,39 ms** | ≈1,6× |
| kernels `surface/surface intersection` (3 повторных) | 6,68–6,88 ms | **4,11–4,36 ms** | ≈1,6× |

Семантика подразбиения не изменилась: `excluded=3215`,
`unresolved=1779`, `boxes=8192` — те же, что до оптимизации.
Остальные kernels без изменений: curve/curve 1,53–1,55 ms, adaptive
tessellation 656–665 ms, LOD 2,40–2,49 ms. Лог:
`bench-kernels-ss-split.log`.

### Проверка

- `cargo test -p nurbs-core --lib -- split_bit`: bit-identity тест passed.
- `excessive_ss_intersection_dispatch_contracts` (1),
  `excessive_public_kernel_contracts` (8), `contact_classification` (3) —
  все passed.

## Партия 10: span-hull вместо trim для начальных боксов curve/curve

### Диагноз

`intersect_curve_curve_report` на kernels-fixture (две degree-3 волны,
8 внутренних узлов): 91 бокс, 1,52–1,68 ms → **17 µs/бокс**. Стартовые
span-пары (9×9=81) для каждой пары делали `first.trim(ta)` и
`second.trim(tb)` + `homogeneous4` — измеренный curve `trim` = **2,87 µs**,
т.е. 162 × 2,87 ≈ 0,46 ms из 1,55 ms. Trim выполняет вставку узлов, хотя для
**целого** исходного span'а гомогенная оболочка — это просто активные p+1
авторские контроли.

### Решение

`curve_curve.rs`: helper `span_hull(curve, interval)` находит исходный span по
точному интервалу и возвращает гомогенные активные контроли
(`[p*w, w]`) без knot insertion. В основном цикле для боксов без
унаследованных оболочек сначала пробуется span-hull обоих кривых; если
интервал не совпадает с исходным span'ом (например, clip-shrunk бокс), как
раньше вызывается `trim` + `homogeneous4`. Оболочка авторских контролей
содержит TRIM-оболочку (проверено новым тестом), поэтому Bernstein-исключение
остаётся консервативным.

### Замеры

| Метрика | До | После | Ускорение |
| --- | ---: | ---: | ---: |
| probe curve/curve (4 прогона) | 1,52–1,68 ms | **1,07–1,20 ms** | ≈1,42× |
| kernels curve/curve (3 повторных) | 1,53–1,55 ms | **1,04–1,14 ms** | ≈1,43× |

Семантика не изменилась: `boxes=91`, `excluded=74`, `clipped=7`,
`components=2`, `unresolved=0` — как до оптимизации. Лог:
`bench-kernels-curve-span-hull.log`.

### Проверка

- Новый постоянный тест
  `span_hull_ranges_contain_trimmed_span_hulls_for_random_curves`:
  случайные рациональные кривые степеней 1–4, все исходные span'ы —
  `hull_ranges(span_hull)` обязан содержать `hull_ranges(trim span)` по трём
  осям.
- `cargo test -p nurbs-core --lib -- curve_curve`: 5 passed;
  `excessive_public_kernel_contracts` (8), `curve_self_intersection` (4) —
  passed.

## Партия 11: кэш гомогенных hull'ов в SS-подразбиении

### Диагноз (после партии 9)

SS-ядро на kernels-fixture: 8192 боксов, ~4,1–4,4 ms. На бокс приходилось:
`grids_excluded_ss` ≈130 нс × 8192 ≈ 1,1 ms (дегомогенизация всех точек каждой
сетки), clone сетки ≈0,8 ms (`Vec<Vec<..>>` клонировался на каждого ребёнка
для неразбиваемого операнда), плюс hull пересчитывался заново для обеих сеток
на каждом посещении.

### Решение

`ss_intersection.rs`: введён `SsiGrid { points, lo, hi, diagonal }` — сетка
гомогенных контролей вместе с однократно вычисленными outward-границами
(дегомогенизация + `next_down/up`) и диагональю hull'а. Очередь хранит
`Arc<SsiGrid>`:

- при split разбиваются только сетки разбиваемого операнда (2 новых
  `SsiGrid`), второй операнд передаётся детям через `Arc::clone` — без
  копирования и без повторного hull;
- `grids_excluded_ss` заменён на сравнение уже посчитанных `lo/hi`;
- в floor-ветке `hull_diagonal` двух плоских `Vec` заменён на
  `next_up(ha.diagonal + hb.diagonal)` (та же формула, без аллокаций).

### Замеры

| Метрика | До | После | Ускорение |
| --- | ---: | ---: | ---: |
| probe surface/surface (4 прогона) | 4,05–4,39 ms | **3,30–3,67 ms** | ≈1,22× |
| kernels surface/surface (3 повторных) | 4,11–4,36 ms | **3,20–3,59 ms** | ≈1,27× |

Семантика идентична: `boxes=8192`, `excluded=3215`, `unresolved=1779` —
ровно как до оптимизации. Накопленно к baseline: surface/surface
**≈2,2×** (7,3 → 3,3 ms). Остальные kernels без изменений:
curve/curve 1,11–1,16 ms, adaptive tessellation 654–661 ms,
LOD 2,45–2,48 ms. Лог: `bench-kernels-ssi-cached-hulls.log`.

### Проверка

- `cargo test -p nurbs-core --lib -- ss_intersection`: 58 passed.
- `excessive_ss_intersection_dispatch_contracts` (1),
  `excessive_public_kernel_contracts` (8) — passed.

## Партия 12: flat SS-grids и cheap hull pre-test для curve/curve

### SS: плоские гомогенные сетки

`SsiGrid` переведён с `Vec<Vec<[f64;4]>>` на плоский row-major
`Vec<[f64;4]>` + `rows/cols`. `split_u` пишет оба ребёнка contiguous-срезами
(2 аллокации на split вместо ~10), `split_v` собирает столбец в стековый
буфер и раскладывает обратно в плоские выходы. Арифметика de Casteljau и
порядок обхода не изменились → hull-границы и решения об исключении
побитово те же.

| Метрика | До (партия 11) | После | Ускорение |
| --- | ---: | ---: | ---: |
| probe surface/surface (4 прогона) | 3,30–3,67 ms | **2,90–3,17 ms** | ≈1,13× |
| kernels surface/surface (3 повторных) | 3,20–3,59 ms | **2,56–2,87 ms** | ≈1,25× |

Семантика: `boxes=8192`, `excluded=3215`, `unresolved=1779` — без изменений.

### curve/curve: дешёвый hull pre-test

`curves_excluded` на каждый бокс строит точный интервальный enclosure
(`curve_distance::enclosure`) обеих кривых. Добавлен
`hulls_disjoint(ha, hb)` — консервативная проверка по уже имеющимся авторским
гомогенным оболочкам с outward-округлением. Точный интервальный enclosure
является подмножеством этой оболочки, поэтому disjoint-hull ⇒ прежний
результат `excluded`; интервальный enclosure выполняется только когда
оболочки пересекаются.

| Метрика | До (партия 10) | После | Ускорение |
| --- | ---: | ---: | ---: |
| probe curve/curve (5 прогонов) | 1,07–1,20 ms | **0,86–1,00 ms** | ≈1,23× |
| kernels curve/curve (3 повторных) | 1,11–1,16 ms | **0,89–0,98 ms** | ≈1,25× |

Семантика: `boxes=91`, `excluded=74`, `clipped=7`, `components=2`,
`unresolved=0` — без изменений.

### Накопленно к baseline цели

| Kernel | Baseline | Сейчас | Ускорение |
| --- | ---: | ---: | ---: |
| adaptive tessellation 1e-3 | 1 165 468 µs | ~662 000 µs | **1,76×** |
| watertight LOD ladder | 9 514 µs | ~2 480 µs | **3,84×** |
| surface/surface intersection | ~7 300 µs | ~2 600 µs | **≈2,8×** |
| curve/curve intersection | 2 079 µs | ~920 µs | **≈2,26×** |

Лог: `bench-kernels-flat-hulls.log`.

### Проверка

- `cargo test -p nurbs-core --lib -- ss_intersection`: 58 passed;
  `-- curve_curve`: 5 passed.
- `excessive_ss_intersection_dispatch_contracts` (1),
  `excessive_public_kernel_contracts` (8), `curve_self_intersection` (4) —
  passed.

## Партия 13: allocation-free enclosure cache

### Что изменено

- `bezier_restriction.rs`: `RestrictScratch` + `split_into` + `restrict_into` —
  те же выпуклые подразбиения и интервальные операции, но результат пишется
  в переиспользуемые буферы вызывающего; `split`/`restrict` оставлены как
  обёртки с идентичной арифметикой.
- `restriction_query.rs`: `SpanEnclosureCache::enclosure` больше не создаёт
  `Vec`-ы на каждый restrict: строки v-ограничения хранятся flat
  (`row_controls`), столбцы и результаты подразбиения — в переиспользуемых
  `column`/`restricted`, промежуточные левые/правые ветви — в
  `RestrictScratch`. На один запрос теперь ноль heap-аллокаций после
  прогрева кэша.

### Замеры

| Метрика | До | После |
| --- | ---: | ---: |
| `enclosure` на запрос (paired microbench, 10 000 доменов, 5 раундов) | 5,15–5,60 µs | **5,01–5,06 µs** (≈5 %) |
| kernels adaptive tessellation (3 повторных) | 662 000 µs | 689 000–716 000 µs* |
| kernels остальные | — | в пределах шума (900 µs / 2,6–3,0 ms / 2,4–2,5 ms) |

\* Абсолютные kernels-числа в этом прогоне выше из-за параллельной нагрузки
соседней сессии (все kernel'ы одновременно +8–10 %); paired microbench
показывает небольшой реальный выигрыш enclosure. Лог:
`bench-kernels-allocfree-enclosure.log`.

### Проверка

- Новый постоянный тест
  `cache_scratch_tests::reusable_buffers_preserve_reference_interval_bits`:
  для степеней 1–3, clamped/non-clamped, всех span'ов и 7 видов доменов
  (полный, внутренние, точечные, граничные) `cache.enclosure` побитово равен
  прежнему allocation-варианту (интервалы `lo`/`hi`).
- `cargo test -p nurbs-foundation --tests`: 12 наборов ok, 0 failed.
- `surface_tessellation` (4), `shared_tessellation` (3), `viewer_lod` (8),
  `tessellation_shading` (4) — passed.

## Партия 14: per-cell Bernstein-неты в adaptive tessellation (2,3×)

### Диагноз

После партии 13 `tessellate` на kernels-fixture (tolerance 1e-3, 100 000
ячеек) стоил ~660 ms; стоимость ячейки ≈6,6 µs, из них enclosure ≈5 µs —
оба реstrикта (по U и по V) от span-нета считались заново для каждого
прямоугольника.

### Решение

- `nurbs-foundation`: `SpanNetArena` — арена гомогенных интервальных
  Bernstein-нетов для одного прямоугольника. Корень — span-нет; `split(id,
  axis)` делит прямоугольник ровно пополам одним de Casteljau-проходом по
  одной оси (точный параметр 0,5), освобождая родителя; `bounds(id)` — уже
  посчитанный outward convex hull этого нета (интервальные `div`/`add` с
  origin). `required_bytes(du, dv, max_cells)` даёт оценку памяти для
  allocation-guard'а.
- `nurbs-core` `surface_tessellation`: `Cell` хранит id нета; первичные
  ячейки получают `arena.root(span)`, при split полосы каждый ребёнок
  получает `arena.split(parent, axis)` (одна ось вместо двух restrict-этапов),
  углы считаются тем же validated point sampler'ом. Перед стартом память под
  арену допускается через `ctl.memory.admit` (typed resource error при
  превышении 1 GiB).
- Soundness: `SpanNetArena::bounds` использует интервальные `div`/`add` и
  origin-перенос (первая версия с ручным делением была неконсервативной для
  отрицательных координат — поймано тестом; исправлено). Новый постоянный
  тест `span_net_arena_subdivision_bounds_enclosure_dense_samples`:
  BFS-подразбиение по осям до глубины 3 для степеней 1–3, clamped/non-clamped,
  всех span'ов — плотные сэмплы обязаны лежать в границах каждого узла.

### Замеры

| Метрика | До | После | Ускорение |
| --- | ---: | ---: | ---: |
| probe adaptive tessellation (3 прогона) | ~660 ms | **283–291 ms** | **2,3×** |
| kernels adaptive tessellation (3 повторных) | 655–663 ms | **293–298 ms** | **≈2,25×** |
| Накопленно к baseline 1 165 ms | — | 293 ms | **≈4,0×** |

Семантика: `cells=99836`, `triangles=99840`, `reason=WorkLimit` — как раньше;
`error_upper` отличается в последних разрядах (0.009438854918099362 против
0.009438854918099835) из-за другой (столь же консервативной) композиции
интервальных подразбиений. Лог: `bench-kernels-per-cell-nets.log`.

### Проверка

- `cargo test -p nurbs-foundation --tests`: 12 наборов ok, 0 failed
  (включая новый arena-тест).
- `surface_tessellation` (4), `tessellation_shading` (4),
  `shared_tessellation` (3), `viewer_lod` (8/4), `progress_cancellation` (5),
  `excessive_public_kernel_contracts` (8), `curve_tessellation` (4) — passed.

## Партия 15: две деления на точку в arena-bounds (tessellation +8 %)

### Диагноз

После партии 14 (per-cell неты) `tessellate` стоил 283–291 ms. Инструментовка
(refine-цикл: `iterations=448`, `scanned=7 279 189`, `strips=50 367`,
`cells=99 836`) показала: сканы/перестройка сетки — лишь несколько процентов;
основное — `SpanNetArena::split`, точнее `bounds_of`: на каждого ребёнка
считались `Interval::div` + `Interval::add` для 16 контролей × 3 оси
(48 пар интервальных операций на ребёнка, ~100 тыс. детей).

### Решение

`SpanNetArena::bounds_of`: для положительного знаменателя (все веса строго
положительны) минимум/максимум частного вычисляются **двумя делениями** на
ось-точку по знаку числителя (nlo ≥ 0 → nlo/dhi, nhi/dlo; nhi ≤ 0 →
nlo/dlo, nhi/dhi; смешанный → nlo/dlo, nhi/dlo), затем перенос origin с
`next_down`/`next_up`. Fallback на прежний интервальный `div`+`add` — если
границы веса/числителя не положительны или не конечны.

### Замеры

| Метрика | Партия 14 | После | Ускорение |
| --- | ---: | ---: | ---: |
| probe adaptive tessellation (4 прогона) | 283–291 ms | **261–282 ms** | ≈1,08× |
| kernels adaptive tessellation (3 повторных) | 293–298 ms | **266–272 ms** | ≈1,09× |
| Накопленно к baseline 1 165 ms | — | ~270 ms | **≈4,3×** |

`cells=99836`, `reason=WorkLimit` без изменений; `error_upper` немного
**теснее** (0.009438854918099137 против ...362) при той же консервативности.

### Проверка

- `span_net_arena_subdivision_bounds_enclosure_dense_samples` — passed
  (плотные сэмплы внутри границ каждого узла BFS-подразбиения).
- `cargo test -p nurbs-foundation --tests`: 12 наборов ok, 0 failed.
- `surface_tessellation` (4), `tessellation_shading` (4),
  `shared_tessellation` (3), `progress_cancellation` (5) — passed.

## Партия 16: кэш угловых точек в adaptive tessellation

### Диагноз

После партии 15 `tessellate` стоил 261–282 ms / 99 836 ячеек. Каждая ячейка
оценивала 4 угла через `SurfaceRefSampler::point` (~200 нс), но соседние
ячейки (и ребёнок/родитель при split полосы) используют **точные те же**
параметры (u, v) — до 300 тыс. из 400 тыс. вычислений были дублями.

### Решение

`surface_tessellation`: `CornerCache = HashMap<[u64;2], [f64;3]>` с
детерминированным быстрым хешером (splitmix-микс над `u.to_bits()`/
`v.to_bits()`, без SipHash). `measure_net` сначала ищет угол по точному
bit-ключу, иначе вычисляет и вставляет. Память под кэш допускается через
`ctl.memory.admit` (`max_cells*2` записей). Значения идентичны прямым
вычислениям, поэтому отчёт не меняется.

### Замеры

| Метрика | Партия 15 | После | Ускорение |
| --- | ---: | ---: | ---: |
| probe adaptive tessellation (4 прогона) | 261–282 ms | **244–257 ms** | ≈1,07× |
| kernels adaptive tessellation (повторные) | 266–272 ms | **249–259 ms** | ≈1,05× |
| Накопленно к baseline 1 165 ms | — | ~250 ms | **≈4,6×** |

Отчёт побитово тот же: `cells=99836`, `error=0.009438854918099137`,
`reason=WorkLimit`. Лог: `bench-kernels-corner-cache.log`.

### Проверка

- `surface_tessellation` (4), `tessellation_shading` (4),
  `shared_tessellation` (3), `progress_cancellation` (5),
  `excessive_public_kernel_contracts` (8) — passed.

## Партия 17: reuse буферов и non-rational fast path в arena split

### Диагноз

Микробенч `SpanNetArena::split` (50 000 последовательных половинных
разбиений 4×4-нета): **1,47 µs/split** — при ~50 тыс. split'ов на
kernels-fixture это ≈73 ms из ~250 ms. Внутри: аллокации `left/right` матриц
и столбцов, и `bounds_of` — 6 делений на точку (2 на ось × 3) даже когда все
веса span'а одинаковы (не рациональная поверхность), т.е. знаменатель —
точный `1`.

### Решение

1. **Reuse буферов**: `left_points` = `parent.points` (переиспользуется
   память родителя, только `right_points` — новая аллокация); входные строки/
   столбцы и выходы `split_into` — переиспользуемые `column`/`left_col`/
   `right_col` арены.
2. **Non-rational fast path**: `FlatNet::non_rational = (weights == [1,1])`;
   для таких нетов `bounds_of` не делает ни одного деления — только
   интервальное `add` origin (это и есть точный гомогенный знаменатель 1).
   Рациональные поверхности идут прежним путём с двумя делениями на точку.

### Замеры

| Метрика | Партия 16 | После | Ускорение |
| --- | ---: | ---: | ---: |
| probe adaptive tessellation (steady state, 4 прогона) | 244–257 ms | **171–174 ms** | ≈1,43× |
| kernels adaptive tessellation (3 повторных) | 249–259 ms | **177–183 ms** | ≈1,4× |
| Накопленно к baseline 1 165 ms | — | ~180 ms | **≈6,5×** |
| `SpanNetArena::split` microbench | 1,47 µs | ≈0,6–0,7 µs | ≈2× |

Отчёт не изменился ни на бит: `cells=99836`,
`error=0.009438854918099137`, `reason=WorkLimit` (для non-rational
интервальное `add` эквивалентно прежнему делению на точный 1). Лог:
`bench-kernels-nonrational-bounds.log`.

### Проверка

- `span_net_arena_subdivision_bounds_enclosure_dense_samples` — passed
  (в т.ч. рациональные веса 0.6–1.8 через общий путь).
- `cargo test -p nurbs-foundation --tests`: 12 наборов ok, 0 failed.
- `surface_tessellation` (4), `tessellation_shading` (4),
  `progress_cancellation` (5) — passed.

## Партия 18: in-place замена полосы в refine-цикле (tessellation ×1,4)

### Диагноз

Инструментовка refine-цикла (kernels-fixture, 448 итераций): время в
`max_by` = 13–15 ms, в подсчёте strip = 4,7–4,9 ms, а в **rebuild-цикле** —
162–206 ms из 193–246 ms суммарных. Rebuild копировал все живые ячейки
(`Cell` 160 B, суммарно 7,2 млн копий ≈1,2 GB) на каждое разбиение полосы.

### Решение

Полоса заменяется **на месте**: для ячеек полосы вычисляются два ребёнка,
левый записывается в слот родителя (`*c = ...`), правый — в переиспользуемый
хвостовой буфер `tail`, после чего `grid.append(&mut tail)`. Неизменённые
ячейки больше не копируются; сетка растёт только на `strip` за итерацию.
`grid` и `tail` заранее резервируются на `max_cells` (admission-guard уже
покрывает этот объём). `work`/`max_cells` семантика прежняя (счётчик
оценённых прямоугольников), порядок ячеек в отчёте может отличаться — отчёт
строится по параметрическим ключам, не по порядку.

### Замеры

| Метрика | Партия 17 | После | Ускорение |
| --- | ---: | ---: | ---: |
| probe adaptive tessellation (steady state, 5 прогонов) | 171–174 ms | **120–125 ms** | ≈1,4× |
| kernels adaptive tessellation (3 повторных) | 177–183 ms | **127–129 ms** | ≈1,4× |
| Накопленно к baseline 1 165 ms | — | ~128 ms | **≈9,1×** |

Отчёт идентичен по числам: `cells=99836`, `triangles=99840`,
`error=0.009438854918099137`, `reason=WorkLimit`. Лог:
`bench-kernels-inplace-refine.log`.

### Проверка

- `surface_tessellation` (4), `tessellation_shading` (4),
  `shared_tessellation` (3), `progress_cancellation` (5),
  `excessive_public_kernel_contracts` (8), `curve_tessellation` — passed.

## Партия 19: специализированный midpoint-split арены (tessellation ×1,4)

### Диагноз

Секционные таймеры refine-цикла (kernels-fixture): `max_by` 10,7 ms,
подсчёт strip 5 ms, measure 20–21 ms, append <1 ms, а **split арены** —
~65–70 ms из 122–130 ms. Микробенч: `SpanNetArena::split` = 1,4 µs; внутри —
4 де Casteljau-прохода по 4-точечным строкам/столбцам, каждый через общий
`split_into` с `mul_blend_factor`/`add`/`intersect` на компоненту.

### Решение

`restriction_query::split_midpoint_into`: для **точного** параметра 0,5
каждый дочерний коэффициент — поточечное среднее двух родительских, поэтому
консервативный интервал считается напрямую:
`[next_down((lo_a+lo_b)/2), next_up((hi_a+hi_b)/2)]` (вес дополнительно
пересекается с диапазоном весов span'а, как и раньше). Никаких interval-
произведений и лишних пересечений. Функция используется только ареной
(общий `restrict` для span-кэша не тронут). Аргумент: для любых α∈a, β∈b
точка (α+β)/2 лежит в вычисленном интервале, т.е. подразбиение остаётся
консервативным.

### Замеры

| Метрика | Партия 18 | После | Ускорение |
| --- | ---: | ---: | ---: |
| probe adaptive tessellation (steady state, 4 прогона) | 120–125 ms | **85–89 ms** | ≈1,45× |
| kernels adaptive tessellation (3 повторных) | 127–129 ms | **89,6–89,9 ms** | ≈1,43× |
| Накопленно к baseline 1 165 ms | — | ~90 ms | **≈13×** |

`cells=99836`, `triangles=99840`, `reason=WorkLimit` без изменений;
`error_upper` чуть теснее (0.009438854918098738) при той же консервативности.
Лог: `bench-kernels-midpoint-split.log`.

### Проверка

- `span_net_arena_subdivision_bounds_enclosure_dense_samples` — passed
  (BFS до глубины 3, степени 1–3, clamped/non-clamped).
- `cargo test -p nurbs-foundation --tests`: 12 наборов ok, 0 failed.
- `surface_tessellation` (4), `tessellation_shading` (4),
  `shared_tessellation` (3), `progress_cancellation` (5),
  `excessive_public_kernel_contracts` (8) — passed.

## Партия 20: правильные оси SS-подразбиения + прямой scatter (×1,5, soundness-фикс)

### Найдено

`SsiGrid::split_u/split_v` (и исторические `split_grid_u/split_v`) делили
**не ту ось**: эмпирический тест на trimmed-патче показал, что
`split_grid_u`-левый ребёнок заключает **V-половину**, а не U; при этом
SS-цикл применял его к U-интервалу. То есть интервалы и гомогенные неты
после первого разбиения рассинхронизировались по осям — exclusion-границы
описывали другой подпрямоугольник (потенциально неконсервативно) и
subdivision шёл «зигзагом».

### Решение

`SsiGrid::split_u` теперь подразбивает **U** (каждый U-столбец), `split_v` —
**V** (каждую V-строку), с прямым scatter коэффициентов из стекового
de Casteljau-буфера в плоские дочерние сетки (без промежуточных `Vec` на
строку). Арифметика средних точек побитово совпадает с прежним
`split_homogeneous` (доказано тестом
`ss_split_scatter_tests::direct_scatter_matches_reference_bits`, размеры
2..=27 по обеим осям). Новый регрессионный тест
`split_axis_orientation_tests::ssi_grid_splits_follow_parameter_axes`
фиксирует соответствие осей.

### Замеры

| Метрика | Партия 19 (SS) | После | Ускорение |
| --- | ---: | ---: | ---: |
| probe surface/surface (4 прогона) | 2,63–2,73 ms | **1,76–2,03 ms** | ≈1,45× |
| kernels surface/surface (3 повторных) | 2,63–2,73 ms | **1,75–1,85 ms** | ≈1,5× |
| Накопленно к baseline ~7,3 ms | — | ~1,8 ms | **≈4,0×** |

Семантика исключения изменилась (это **исправление**): на kernels-fixture
`excluded=3215 → 3417`, `unresolved=1779 → 1375` при том же
`boxes=8192`; отсекается больше боксов, «неразрешённых» меньше. Лог:
`bench-kernels-ssi-axis-fix.log`.

### Проверка

- `cargo test -p nurbs-core --lib -- ss_intersection`: **60 passed**
  (включая новые scatter-identity и axis-orientation тесты).
- `excessive_ss_intersection_dispatch_contracts` (1),
  `excessive_public_kernel_contracts` (8) — passed.

## Партия 21: soundness-фикс span-hull (партия 10 отменена) + clip reuse (cc ×1,9)

### Найдено: партия 10 была неконсервативной

`guard_tests_integration::span_hull_ranges_contain_trimmed_span_hulls_for_random_curves`
проверял только полный span, но `span_hull` (партия 10) брала **авторские
B-spline контроли** и далее они подразбивались `split_homogeneous`. Для
non-clamped span активные контроли — **не** коэффициенты Бернштейна, поэтому
de Casteljau-половины не обязаны заключать половины сегмента. Симптом:
тест `wavy_pair_box_count_does_not_increase_with_clipping` (существовал до
нашей серии) начал падать с партии 9: clipped-путь находил 5 компонент,
plain — 1, т.е. exclusion выкидывал реальные пересечения.

### Решение

1. `span_hull` теперь строит **истинный Bernstein-нет** через
   `Curve::trim(span)` + гомогенизацию (trim материализует clamped Bézier-
   сегмент) и вычисляется **один раз на span**, а не на пару span'ов:
   18 тримов вместо 162 на kernels-fixture.
2. Очередь initial-боксов сразу получает `Some(net)`; `untouched`
   определяется по `depth == 0` (clip-shrunk боксы re-trim'ятся как раньше).
3. `hulls_disjoint` pre-test сохранён — теперь на корректных Бернштейн-нет.
4. `bezier_clip::clip_pair`: Bézier-куски пересчитываются только при реальном
   сужении интервала (2 трима/раунд вместо 4); значения и порядок
   `clip_one_direction` не менялись.
5. `spans()` больше не пересчитывается для второй кривой на каждый span
   первой (было 10 `decompose()` на 2 кривые).
6. Новый регрессионный тест
   `subdivided_span_hull_encloses_span_halves`: случайные рациональные кривые
   степеней 1–4, все span'ы — обе половины после `split_homogeneous` обязаны
   содержать плотные сэмплы.

### Замеры

| Метрика | Партия 17 | После | Ускорение |
| --- | ---: | ---: | ---: |
| `wavy_pair` plain/clipped components | 1 vs 5 (сломано) | **равны (5 vs 5)** | soundness |
| probe curve/curve (5 прогонов) | 0,86–1,07 ms | **0,48–0,61 ms** | ≈1,9× |
| kernels curve/curve (3 повторных) | 0,86–1,04 ms | **0,48–0,52 ms** | ≈2,0× |
| Накопленно к baseline 2 079 µs | — | ~500 µs | **≈4,2×** |

Семантика на kernels-fixture: `boxes=91, excluded=74, clipped=7,
components=2, unresolved=0` — как и до партии 18. Лог:
`bench-kernels-cc-soundness.log`.

### Проверка

- `cargo test -p nurbs-core --lib -- curve_curve bezier_clip`: 14 passed
  (включая `wavy_pair_box_count_does_not_increase_with_clipping` и новый
  `subdivided_span_hull_encloses_span_halves`).
- `excessive_planar_curve_curve_contracts` (4),
  `curve_self_intersection` (2), `excessive_public_kernel_contracts` (8) —
  passed.

## Партия 22: taylor-джеты только до 2-го порядка (LOD ×1,19)

### Диагноз

LOD-проба: `tessellate_lods` = 2,4–2,5 ms, из них `shared_tessellation` =
2,37–2,49 ms, normals+closed ≈70 µs. Внутри shared (инструментовка
`append_cell_triangles`): `taylor_cell` = **1,75 ms** (75 %), enclosure = 0,6 ms,
box_distance = 10 µs. `taylor_cell` вызывает
`jets::calculate_with_corner_images`, который строил джеты **до 3-го порядка**,
хотя для связанной оценки используются только вторые производные
(`j[2][0]`, `j[1][1]`, `j[0][2]`) и угловые образы.

### Решение

`calculate_with_corner_images` строит джеты до 2-го порядка: 6 difference-
сетей вместо 20 и 6 клонированных сетей вместо 10. Значения читаемых
коэффициентов не меняются (каждый `(a,b)`-джет считается независимо от
`max_order`), поэтому отчёт LOD идентичен.

### Замеры

| Метрика | Партия 21 | После | Ускорение |
| --- | ---: | ---: | ---: |
| kernels watertight LOD ladder (3 повторных) | 2,40–2,52 ms | **1,96–2,08 ms** | ≈1,19× |
| Накопленно к baseline 9 514 µs | — | ~2 030 µs | **≈4,7×** |

`tessellate_lods` отдаёт те же уровни (segments 2 и 8 на kernels-fixture).
Остальные kernels без изменений: cc ≈0,49–0,53 ms, ss ≈1,71–1,86 ms,
adaptive tessellation ≈90 700–91 000 µs. Лог:
`bench-kernels-taylor-order2.log`.

### Проверка

- `cargo test -p nurbs-core --lib -- surface_measure`: 10 passed;
  `-- jets`: 106 passed.
- `shared_tessellation` (3), `tessellation_shading` (4), `viewer_lod` (4),
  `progress_cancellation` (5) — passed.

## Партия 23: point-sampler для вершин shared-сетки + полная проверка серии

### Изменение

`shared_tessellation`: вершины регулярной сетки LOD вычисляются
`SurfaceRefSampler::point` (валидированный point-path) вместо полного
`evaluate(u, v)` — джет-рекуррентные производные здесь не читаются.
Побитовая эквивалентность `point` и `evaluate(...).point` покрыта
эквивалентными тестами nurbs-geometry из партий 1–2; тесты LOD/shared
проходят без изменений.

### Замеры

| Метрика | Партия 22 | После |
| --- | ---: | ---: |
| kernels watertight LOD ladder (3 повторных) | 1,96–2,08 ms | **1,96–2,00 ms** |
| остальные kernels | — | в пределах шума |

### Полная проверка серии (20 раундов)

- `cargo test -p nurbs-core --lib`: **2059 passed, 1 failed, 1 ignored**.
  Единственный сбой — `sweeps::fibered_volume::tests::insufficient_height_control_order_is_unresolved_even_for_a_monotone_curve`
  (`assertion !r.embedding_certified`). Проверено в отдельном worktree на
  **baseline b558dc9d4**: тест падает там так же → дефект **предсуществующий**
  и не связан с оптимизациями; к sweeps в этой серии изменений не было.
- Целевые наборы всех партий (foundation 12 наборов, LOD/shared/adaptive
  tessellation, SS/CC, budgets/progress, contract-наборы) — зелёные.
- Новые постоянные регрессионные тесты серии: bit-identity split'а,
  scatter-identity SS-сеток, axis-orientation SS, arena-подразбиения,
  span-hull subdivision soundness, cache-scratch bitwise.

Лог: `bench-kernels-lod-point-sampler.log`.

## Партия 24: кэш span-нетов для taylor-джетов (LOD ×1,22)

### Диагноз

Микробенч `jets::calculate_with_corner_images` на клетке 4×4: всего
**15,1 µs**, из них `original_span_net` (blossom-конверсия span в Bernstein-нет
для конкретного cell-domain) — **9,54 µs**, дифференцирование — 5,6 µs.
Конверсия повторялась для каждой клетки, хотя клетки одного span'а делят
дорогую span-конверсию.

### Решение

`jets::SpanNetCache` (per-surface): full-span Bernstein-нет конвертируется
**один раз на span**, затем клетка получает нет дешёвым двухосевым
ограничением (`restrict_net`, de Casteljau по интервалам) и дифференцируется.
`shared_tessellation` создаёт кэш на патч и передаёт его в `taylor_cell`
(сигнатуры `taylor_cell`/`append_cell_triangles` расширены). Ограничение
интервального span-нета консервативно, поэтому taylor-оболочки остаются
верхними оценками; тесты сходимости/консервативности shared tessellation
проходят.

### Замеры

| Метрика | Партия 23 | После | Ускорение |
| --- | ---: | ---: | ---: |
| kernels watertight LOD ladder (3 повторных) | 1,96–2,00 ms | **1,57–1,67 ms** | ≈1,22× |
| Накопленно к baseline 9 514 µs | — | ~1 630 µs | **≈5,8×** |

Остальные kernels без изменений: cc ≈0,49–0,51 ms, ss ≈1,75–1,81 ms,
adaptive tessellation ≈90 550–91 480 µs. Лог:
`bench-kernels-span-cached-jets.log`.

### Проверка

- `cargo test -p nurbs-core --lib -- surface_measure`: 10 passed;
  `-- jets`: 106 passed.
- `shared_tessellation` (3), `tessellation_shading` (4), `viewer_lod` (4),
  `progress_cancellation` (5) — passed, включая
  `deviation_bounds_converge_quadratically_and_stay_conservative` и
  `cells_across_knots_keep_a_conservative_bound`.

## Партия 25: общие span-неты для стартовых клеток SS (×1,22)

### Диагноз

Инструментовка SS-цикла: `trim` стартовых клеток = **0,6 ms** из ≈1,75 ms
(32 вызова `Surface::trim` ≈19 µs каждый), split = ≈0,7–1,0 ms (с накладными
таймеров), exclusion ≈0,13 ms, guard ≈0,15 ms. Каждая из `cells_a × cells_b`
стартовых пар заново строила `trim(uv)`/`trim(st)` для тех же 4+4 span-клеток.

### Решение

Стартовые span-клетки материализуются по одному разу на поверхность:
`nets_a: Vec<Arc<SsiGrid>>`, `nets_b` (4+4 `trim` вместо 32), и все пары
получают `Some(net)` сразу при постановке в очередь. Дети по-прежнему
получают неты из split. Семантика не меняется: те же trim'ы, те же границы.

### Замеры

| Метрика | Партия 24 | После | Ускорение |
| --- | ---: | ---: | ---: |
| probe surface/surface (5 прогонов) | 1,75–1,85 ms | **1,42–1,50 ms** | ≈1,22× |
| kernels surface/surface (3 повторных) | 1,75–1,81 ms | **1,42–1,48 ms** | ≈1,22× |
| Накопленно к baseline ~7,3 ms | — | ~1,45 ms | **≈5,0×** |

Отчёт идентичен: `boxes=8192`, `excluded=3417`, `unresolved=1375`.
Остальные kernels: cc ≈0,47–0,51 ms, adaptive tessellation ≈89–91 ms,
LOD ≈1,55–1,66 ms. Лог: `bench-kernels-ssi-span-nets.log`.

### Проверка

- `cargo test -p nurbs-core --lib -- ss_intersection`: 60 passed.
- `excessive_ss_intersection_dispatch_contracts` (1) — passed.

## Партия 26: clip по авторским hull'ам и отказ от interval-fallback (cc ×1,65)

### Диагноз

Инструментовка cc-цикла после партии 21: loop ≈0,39 ms, из них clip ≈0,24 ms
(17 вызовов × ≈14 µs), exclude ≈0,08–0,10 ms, resolve ≈0,05 ms. Внутри clip —
два стартовых `trim` на вызов (≈2,9 µs каждый) + повторные trim'ы при сужении
интервалов. Счётчики показали: **все 74 исключения** на kernels-fixture даёт
hull-pretest, а interval-enclosure (`curves_excluded`) не исключил ни одной
клетки, но стоил ≈0,09 ms на 17 вызовов.

### Решение

1. `bezier_clip::clip_pair_with_hulls(a, b, ta, tb, ha, hb, budget)`:
   стартовые евклидовы контроли/веса берутся дегомогенизацией **авторских
   Bernstein-hull'ов** (`ha`/`hb` уже построены циклом), без двух начальных
   trim'ов. `clip_pair` (для тестов) делегирует с `None`.
2. `curve_curve`: exclusion — только `hulls_disjoint` по trim-based
   Bernstein-оболочкам (sound: контрольная оболочка содержит сегмент; clip
   остаётся сертифицированным фильтром). `curves_excluded` оставлен для
   регрессионных тестов исключения (`cfg_attr` test-only).
3. Удалена мёртвая `jets::calculate_with_corner_images` (заменена
   `SpanNetCache` в партии 24), `clip_pair` помечен test-only.

### Замеры

| Метрика | Партия 25 | После | Ускорение |
| --- | ---: | ---: | ---: |
| probe curve/curve (5 прогонов) | 0,48–0,50 ms | **0,29–0,31 ms** | ≈1,6× |
| kernels curve/curve (3 повторных) | 0,47–0,51 ms | **0,290–0,299 ms** | ≈1,65× |
| Накопленно к baseline 2 079 µs | — | ~295 µs | **≈7,0×** |

Семантика на kernels-fixture прежняя: `boxes=91, excluded=74, clipped=7,
components=2, unresolved=0`. Остальные kernels: ss ≈1,42–1,46 ms,
adaptive ≈89,5 ms, LOD ≈1,65–1,69 ms. Лог: `bench-kernels-cc-hull-clip.log`.

### Проверка

- `cargo test -p nurbs-core --lib -- curve_curve bezier_clip`: 14 passed
  (включая `wavy_pair_box_count_does_not_increase_with_clipping`).
- `-- jets`: 106 passed; `-- surface_measure`: 10 passed.
- `excessive_planar_curve_curve_contracts` (4), `curve_self_intersection` (2),
  `excessive_public_kernel_contracts` (8) — passed.

## Партия 27: consuming split и ленивая диагональ SS-сеток (×1,06)

### Что изменено

- `SsiGrid::split_u/split_v` теперь **потребляют** сетку (`self`): левый
  ребёнок получает буфер `points` родителя (столбцы/строки перезаписываются
  только после чтения в стековый de Casteljau-буфер), правый — новая
  аллокация. В цикле используется `into_grid(Arc)` = `Arc::try_unwrap` с
  fallback-клоном (разбиваемый операнд обычно уникален).
- `diagonal` больше не хранится: считается лениво `SsiGrid::diagonal()` только
  в floor-ветке (десятки боксов), а не на ~100 тыс. детей (убраны sqrt/умно-
  жения из горячего пути `SsiGrid::new`).
- Границы hull'а по-прежнему считаются при создании ребёнка
  (`compute_bounds`), поэтому exclusion-семантика не менялась.

### Замеры

| Метрика | Партия 26 | После | Ускорение |
| --- | ---: | ---: | ---: |
| kernels surface/surface (3 повторных) | 1,42–1,48 ms | **1,325–1,372 ms** | ≈1,06× |
| Накопленно к baseline ~7,3 ms | — | ≈1,35 ms | **≈5,4×** |

Микробенч: `split + построение родителя` = 0,265 µs; сам split ≈0,15–0,20 µs —
почти без изменений, выигрыш дала ленивая диагональ и меньше аллокаций.
Семантика: `boxes=8192`, `excluded=3417`, `unresolved=1375` без изменений.
Остальные kernels: cc ≈0,287–0,290 ms, adaptive ≈90,9–91,9 ms,
LOD ≈1,64–1,67 ms. Лог: `bench-kernels-ssi-consuming-split.log`.

### Проверка

- `cargo test -p nurbs-core --lib -- ss_intersection`: 60 passed (включая
  scatter-identity и axis-orientation тесты, обновлённые под consuming API).
- `excessive_ss_intersection_dispatch_contracts` (1),
  `excessive_public_kernel_contracts` (8) — passed.

## Партия 28: предвычисленные span-списки кэша + negative result по jets

### Изменение

`SpanEnclosureCache` теперь один раз при создании вычисляет natural-домен и
списки span'ов по обеим осям (и валидирует поверхность лениво, один раз вместо
каждого `rectangle_enclosure`). На запрос список span'ов перекладывается через
`std::mem::take` и восстанавливается в том числе при ошибке — без аллокаций.
Результаты `rectangle_enclosure` **побитово прежние** (те же span'ы, та же
валидация, тот же fold), поэтому семантика не менялась.

### Замеры

| Метрика | Партия 27 | После |
| --- | ---: | ---: |
| kernels watertight LOD ladder (3 повторных) | 1,64–1,67 ms | **1,60–1,66 ms** |
| остальные kernels | — | в пределах шума |

Остальной LOD-времени (по инструментовке): taylor ≈1,0 ms, enclosure ≈0,56 ms;
накладные `rectangle_enclosure` (validate+spans) оказались малы (~0,2 µs/клетку),
поэтому выигрыш в пределах шума. Лог: `bench-kernels-cache-precompute.log`.

### Negative result: инкрементальные derivative-неты в jets

Попытка строить derivative-неты `jets_from_net` инкрементально (по одному
`difference` на узел из родителя вместо полного пересчёта) дала **регресс**:
LOD 1,63 → 2,38 ms (taylor 963 → 1241 µs) из-за клонирования родительских
сетей и `Vec<Vec<Option<Net>>>`-аллокаций. Изменение откатано; в коммит не
вошло.

### Проверка

- `cargo test -p nurbs-foundation --tests`: 12 наборов ok, 0 failed.
- `span_enclosure_cache` (4), `shared_tessellation` (3), `viewer_lod` (4) —
  passed.

## Партия 29: специализированные джеты 2-го порядка (LOD ×1,22)

### Диагноз

После партии 24 taylor в LOD ≈1,0 ms из ≈1,63 ms; внутри — `jets_from_net`
(заказ 2) строит derivative-неты с **шестью клонами** и **восемью difference-
проходами**, из которых для порядка 2 нужны только 6 коэффициентов `h[a][b]`
(a+b≤2).

### Решение

`jets::jets_second_order`: derivative-неты строятся от родителя по одному
`difference` (du, dv; затем duu/duv от du, dvv от dv) — **два** небольших клона
и **пять** difference-проходов; `accumulate_ranges` считает min/max в том же
порядке обхода, что и прежде (значения `h` побитово прежние), затем тот же
`quotient(h, 2)`. `SpanNetCache` использует эту функцию вместо generic
`jets_from_net(..., 2)`. Предыдущий negative result (lane-Vec с клонами
родителей) не повторяется: клонов всего два, без `Vec<Vec<Option<Net>>>`.

### Замеры

| Метрика | Партия 25 | После | Ускорение |
| --- | ---: | ---: | ---: |
| probe watertight LOD (4 прогона) | 1,60–1,66 ms | **1,32–1,49 ms** | ≈1,2× |
| kernels watertight LOD (3 повторных) | 1,60–1,66 ms | **1,32–1,43 ms** | ≈1,22× |
| Накопленно к baseline 9 514 µs | — | ~1 350 µs | **≈7,0×** |

Остальные kernels: cc ≈0,286–0,348 ms, ss ≈1,39–1,52 ms, adaptive ≈87–104 ms
(шум параллельной нагрузки). Лог:
`bench-kernels-jets-order2-specialized.log`.

### Проверка

- `cargo test -p nurbs-core --lib -- jets`: 106 passed.
- `shared_tessellation` (3), `viewer_lod` (4), `tessellation_shading` (4),
  `progress_cancellation` (5) — passed, включая консервативность и
  квадратичную сходимость оценок.

## Партия 30: кэш v-полос в rectangle_enclosure (LOD ×1,10)

### Диагноз

После партии 29 LOD ≈1,32–1,43 ms; enclosure ≈0,55 ms. В uniform-сетке LOD
цикл идёт `i` (u) внешним, `j` (v) внутренним, поэтому каждая v-полоса (и её
`SpanEnclosureCache`-ограничение строк по v) пересчитывается для каждой
u-колонки — до 8 раз на одну и ту же полосу.

### Решение

`SpanEnclosureCache`: приватный `enclosed_rect_with_rows_cache` — v-ограниченные
строки span-нета кэшируются по ключу `(span, v-domain bits)`; `rectangle_enclosure`
использует этот вариант. Значения строк **побитово те же**, что при
пересчёте, поэтому enclosure и отчёт LOD не меняются. Кэш живёт в пределах
одного `tessellate_with`-вызова (≤128 полос на патч, ≈1 KB каждая).

### Замеры

| Метрика | Партия 29 | После | Ускорение |
| --- | ---: | ---: | ---: |
| probe watertight LOD (5 прогонов) | 1,32–1,49 ms | **1,22–1,25 ms** | ≈1,1× |
| kernels watertight LOD (3 повторных) | 1,32–1,43 ms | **1,19–1,24 ms** | ≈1,10× |
| Накопленно к baseline 9 514 µs | — | ~1 220 µs | **≈7,8×** |

Остальные kernels: cc ≈0,283–0,298 ms, ss ≈1,356–1,391 ms,
adaptive ≈87–92 ms. Лог: `bench-kernels-enclosure-rows-cache.log`.

### Проверка

- `cargo test -p nurbs-foundation --tests`: 12 наборов ok, 0 failed
  (`span_enclosure_cache` 4).
- `shared_tessellation` (3), `viewer_lod` (4), `tessellation_shading` (4),
  `progress_cancellation` (5) — passed.

## Партия 31: кэш v-полос в taylor-ограничении (LOD ×1,13)

### Диагноз

После партии 30 LOD ≈1,19–1,24 ms; доминирует taylor. `SpanNetCache`
ограничивал полный span-нет до клетки (v-строки, затем u-столбцы) заново для
каждой клетки, хотя в uniform-сетке одна и та же v-полоса повторяется для
всех u-колонок строки.

### Решение

`jets::SpanNetCache`: v-ограниченные строки span-нета кэшируются по ключу
`(span, v-domain bits)` (`RowsBand { flat, rows, row_len }`); при промахе они
считаются один раз, при попадании копируются и разворачиваются u-ограничением
в клеточный нет. Арифметика и порядок те же (restrict_piece), значения
битово идентичны прежнему `restrict_net`, поэтому taylor-оценки и отчёт LOD
не меняются. Кэш ограничен одним `tessellate_with` (≤128 полос).

### Замеры

| Метрика | Партия 30 | После | Ускорение |
| --- | ---: | ---: | ---: |
| probe watertight LOD (5 прогонов) | 1,19–1,24 ms | **1,06–1,13 ms** | ≈1,13× |
| kernels watertight LOD (3 повторных) | 1,19–1,24 ms | **1,09–1,12 ms** | ≈1,13× |
| Накопленно к baseline 9 514 µs | — | ~1 100 µs | **≈8,7×** |

Остальные kernels: cc ≈0,280–0,309 ms, ss ≈1,345–1,364 ms,
adaptive ≈85,1–86,0 ms. Лог: `bench-kernels-jets-rows-cache.log`.

### Проверка

- `cargo test -p nurbs-core --lib -- jets`: 106 passed.
- `shared_tessellation` (3), `viewer_lod` (4), `tessellation_shading` (4),
  `progress_cancellation` (5) — passed.

## Партия 32: Rc вместо Arc для SS-сеток + полная проверка после раундов 20–28

### Изменение

`ss_intersection`: SS-сетки в очереди подразбиения хранятся в `std::rc::Rc`
вместо `std::sync::Arc` (обход однопоточный, атомарные счётчики не нужны).
Семантика не менялась.

### Замеры (A/B в одном окружении)

| Вариант | surface/surface, 4 прогона |
| --- | ---: |
| `Arc` | 1,40–1,75 ms (шум параллельной нагрузки) |
| `Rc` | **1,341–1,373 ms** |
| kernels (3 повторных, потом) | **1,341–1,351 ms** |

Выигрыш в пределах шума окружения; `Rc` оставлен как корректно более дешёвый
(неатомарные refcount). Лог: `bench-kernels-rc-grids-verify.log`.

### Полная проверка (после раундов 21–28)

- `cargo test -p nurbs-core --lib`: **2059 passed, 1 failed, 1 ignored**.
  Единственный сбой — предсуществующий
  `sweeps::fibered_volume::tests::insufficient_height_control_order_is_unresolved_even_for_a_monotone_curve`
  (падает и на baseline `b558dc9d4`, к оптимизациям не относится).
- `cargo test -p nurbs-foundation --tests`: 12 наборов ok, 0 failed.
- `ss_intersection` (60), `excessive_ss_intersection_dispatch_contracts` (1),
  `excessive_public_kernel_contracts` (8) — passed.

## Партия 33: hot-loop раскладка SurfaceEvaluator (оценка ×1,21)

### Диагноз

`SurfaceEvaluator::evaluate` (полные джеты до 2-го порядка) на 4096 точках
занимал 1956 µs (≈478 нс/точку), тогда как point-only sampler — 305 µs
(≈74 нс/точку). В hot-loop на каждый член суммы (16 членов) приходилось
**96 делений** `weights[iu][iv] / scale` (по одному на каждый из 6
derivative-аккумуляторов) и **18 вычитаний** `control - origin`.

### Решение

- Вес `w/scale` вынесен из цикла по derivative-аккумуляторам: считается
  один раз на контрольную точку (16 делений вместо 96); для поверхностей с
  одинаковыми весами (`uniform_weights`, вычислено в конструкторе) —
  множитель равен ровно `1.0` и деление не выполняется вовсе.
- `control - origin` вынесено в общий `delta[3]` (3 вычитания на точку вместо
  18), умножения `coefficient * delta[d]` — как раньше.
- Порядок накопления по каждому аккумулятору (row-major по (j,k)) сохранён,
  поэтому **compensated-суммы и все поля `Evaluation` побитово прежние**
  (перестановка только предвычисленных множителей, арифметика та же).

### Замеры (`cargo bench -p nurbs-geometry --bench evaluation`, 3 прогона)

| Метрика | До (лучшее в серии) | После | Ускорение |
| --- | ---: | ---: | ---: |
| cached SurfaceEvaluator, 4096 точек | 1956 µs (478 нс/точку) | **1592–1622 µs (389–396 нс)** | **≈1,21×** |
| curve evaluator | 603,5 µs | 603,8–651,6 µs | без изменений |
| point-only sampler / jet sampler | 305 / 782 µs | 299–305 / 766–781 µs | без изменений |

Лог: `bench-evaluation-layout.log`.

### Проверка

- `cargo test -p nurbs-geometry --lib`: 62 passed;
  `--tests`: все наборы ok, 0 failed.

## Партия 34: смешанные аккумуляторы SurfaceEvaluator (оценка ×1,7)

### Диагноз

После партии 33 `SurfaceEvaluator::evaluate` стоил 1592–1622 µs на 4096
точек (389–396 нс). Быстрый validated-путь `Surface::evaluate_validated_with`
даёт ~190 нс, но не заполняет `rounding_bound`. Основная разница —
**24 CompensatedSum-аккумулятора** (6 derivative-компонент × 4), при том что
публичная гарантия округления (`rounding_bound`) строится только из
гомогенных координат точки.

### Решение

- Точка (x, y, z) и её гомогенный вес аккумулируются прежними
  CompensatedSum — значения точки и `rounding_bound` **побитово прежние**.
- Пять derivative-векторов (`hu, hv, huu, huv, hvv`) аккумулируются обычными
  f64-суммами (как в быстром validated-пути); `Evaluation` не даёт для них
  гарантии округления, только конечность/непрерывность. Порядок сложения
  сохранён (row-major по (j,k)).
- `delta[3]` и вес по-прежнему выносятся из цикла (партия 33).

### Замеры

| Метрика | Партия 33 | После | Ускорение |
| --- | ---: | ---: | ---: |
| `bench evaluation` cached SurfaceEvaluator, 4096 точек (3 прогона) | 1592–1622 µs (389–396 нс) | **919–950 µs (224–232 нс)** | ≈1,7× |
| накопленно от 1956 µs (начало серии) | — | ~930 µs | **≈2,1×** |
| `bench surface_evaluation`: evaluator/sampler | ~2,4× (начало серии) | **0,85×** (226–230 нс против 193–195 нс у sampler) | — |
| curve evaluator | 603–651 µs | 620–626 µs | без изменений |

Лог: `bench-evaluation-mixed-accumulators.log` (включая
`bench surface_evaluation` из nurbs-core).

### Проверка

- `cargo test -p nurbs-geometry --lib`: 62 passed; `--tests`: все наборы ok.
- `cargo test -p nurbs-core --test surface_evaluator`: passed.

## Партия 35: смешанные аккумуляторы CurveEvaluator (кривая ×1,09)

### Диагноз

`CurveEvaluator::evaluate` использовал CompensatedSum для **12** аккумуляторов
(weight, w1, w2, point[dim], d1[dim], d2[dim]), тогда как публичный
`rounding_bound` строится только из точки и гомогенного веса. Стоимость —
603–626 µs на 4096 точек.

### Решение

- `weight` и `point[dim]` остаются CompensatedSum — значения точки и
  `rounding_bound` **побитово прежние**.
- `w1`, `w2`, `d1[dim]`, `d2[dim]` аккумулируются обычными f64-суммами
  (порядок сложения сохранён; для производных API не даёт гарантии
  округления).

### Замеры (`bench evaluation`, 5 прогонов после стабилизации)

| Метрика | Партия 34 | После | Ускорение |
| --- | ---: | ---: | ---: |
| cached CurveEvaluator, 4096 точек | 603–626 µs | **517–600 µs** (медиана ≈571) | ≈1,09× |
| full-jet sampler для сравнения | 655–694 µs | 655–694 µs | — (теперь evaluator быстрее) |
| cached SurfaceEvaluator | 919–993 µs | 924–993 µs | без изменений |

Первый прогон бенча после правки попал в окно параллельной нагрузки
поверхность-числа скакали до 1387–1888 µs; после стабилизации — прежние
919–993 µs. Лог: `bench-evaluation-curve-mixed.log`.

### Проверка

- `cargo test -p nurbs-geometry --lib`: 62 passed; `--tests` — ok, 0 failed.

## Партия 36: дешёвый conservative hull для SS-сеток (×~1,2)

### Диагноз

SS-цикл с инструментовкой: loop ≈1,68–1,85 ms, из них **split** ≈1,08–1,20 ms
(≈4775 split'ов), exclusion ≈0,14 ms. В `SsiGrid::split_u/v` каждый ребёнок
строит Cartesian hull через **3 деления на точку** (16 точек → 48 делений на
ребёнка).

### Решение

`SsiGrid::compute_bounds` считает conservative-оболочку без дегомогенизации
каждой точки: границы `p/w` по всему набору достигаются на одной из четырёх
комбинаций (p_lo/p_hi × w_lo/w_hi), т.е. **12 делений на ребёнка** вместо 48
(±переход в fallback, если веса не положительны/не конечны).
Для поверхностей с одинаковыми весами (типичный non-rational случай, включая
kernels-fixture: все веса 1) результат **побитово прежний**; для рациональных
поверхностей оболочка может быть чуть шире, но остаётся консервативной
(exclusion никогда не станет ложным).

### Замеры (A/B, соседние окна; окружение сильно шумело из-за параллельной нагрузки)

| Метрика | До | После |
| --- | ---: | ---: |
| kernels surface/surface (3 прогона подряд) | 1584–1717 µs | **1292–1330 µs** |
| probe surface/surface (4 прогона) | 1,45–1,75 ms | 1,45–1,75 ms |

Семантика на kernels-fixture не изменилась ни на бит: `boxes=8192`,
`excluded=3417`, `unresolved=1375`, `components=0` (веса 1 → bounds совпадают).
Более поздние прогоны kernels попали в тяжёлое окно нагрузки (все kernel'ы
замедлились в 2–3 раза), поэтому выигрыш заявлен по A/B-паре.
Лог: `bench-kernels-ssi-cheap-hull.log`.

### Проверка

- `cargo test -p nurbs-core --lib -- ss_intersection`: 60 passed.
- `excessive_ss_intersection_dispatch_contracts` (1) — passed.

## Партия 37: negative results по adaptive tessellation (изменений в коде нет)

Цель раунда — уменьшить `SpanNetArena::split` (≈37–40 ms из ≈85–90 ms в
`tessellate`, ~50 тыс. split'ов) и скан выбора худшей ячейки (~10 ms).
Обе попытки измерены и **откачены**:

1. **Branch-free uniform midpoint splitter** (non-rational путь: 3 компоненты
   вместо 4, без clamp веса, выбор функции один раз на split). Микробенч
   `SpanNetArena::split`: 626–696 нс против 631 нс у прежнего варианта —
   выигрыша нет: стоимость определяется scatter/аллокацией правого ребёнка и
   интервальной арифметикой по 3 компонентам, а не 4-й компонентой веса.
2. **Лениво-инвалидируемая двоичная куча** для выбора максимальной ошибки
   вместо линейного `max_by`. A/B в одном окне: probe `tessellate`
   **138–166 ms** против **92–108 ms** у `max_by` — регресс ≈1,5× из-за ~100
   тыс. push'ей и протухших записей. Откачено.

Состояние лучших результатов не изменилось (adaptive ≈85–90 ms, LOD ≈1,1 ms,
SS ≈1,29–1,35 ms, CC ≈0,29 ms). Проверка после откатов: `surface_tessellation`
(4), `tessellation_shading` (4), `shared_tessellation` (3),
`nurbs-foundation` 12 наборов — зелёные.

## Итог серии оптимизаций (раунды 1–35)

### Результаты по бенчмаркам (лучшие подтверждённые значения)

| Kernel | Baseline | Итог | Ускорение |
| --- | ---: | ---: | ---: |
| adaptive tessellation 1e-3 | 1 165 468 µs | ≈85 000 µs | **≈13,7×** |
| watertight LOD ladder | 9 514 µs | ≈1 100 µs | **≈8,7×** |
| surface/surface intersection | ≈7 300 µs | ≈1 292 µs | **≈5,6×** |
| curve/curve intersection | 2 079 µs | ≈295 µs | **≈7,0×** |
| `SurfaceEvaluator` (полный джет, 1 точка) | ≈478 нс | ≈228 нс | **≈2,1×** |
| `CurveEvaluator` (полный джет, 1 точка) | — | ≈140 нс | — |

Основные рычаги: point-only пути и span-basis (nurbs-geometry), per-span
Bernstein-кэши и arena-подразбиение (tessellation/LOD), in-place refine-цикл,
allocation-free split/clip в SS/CC, исправления осей подразбиения и
Bernstein-soundness, тaylor-джеты только нужного порядка, compensated-точка
при plain-производных в evaluator'ах.

### Soundness-исправления, найденные по ходу

1. SS: `split_grid_u/v` исторически делили не ту ось; `SsiGrid`-сплиты
   приведены к параметрическим осям (регрессионные тесты orientation и
   scatter-identity).
2. CC: авторские B-spline контроли нельзя подразбивать как Бернштейн вне
   clamped-span; span-неты теперь строятся через `trim` (true Bernstein),
   добавлен тест `subdivided_span_hull_encloses_span_halves`.
3. Проверены и сохранены существующие инварианты: `wavy_pair` (components
   plain/clipped), консервативность и квадратичная сходимость оценок LOD,
   bitwise-эквивалентности split/scatter/cache-путей.

### Проверка (финальный прогон)

- `cargo test -p nurbs-core --lib`: **2059 passed, 1 failed, 1 ignored**;
  единственный сбой — предсуществующий `sweeps::fibered_volume::...`
  (падает и на baseline `b558dc9d4`, к серии не относится).
- `cargo test -p nurbs-foundation --tests`: 12 наборов ok.
- `cargo test -p nurbs-geometry --tests`: 9 наборов ok.
- Целевые наборы серии (tessellation/shared/LOD/SS/CC/evaluator/contracts/
  budgets) — зелёные на протяжении всех раундов.

### Negative results (зафиксированы, чтобы не повторять)

- heap-priority refine вместо strip-split (регресс 1.4 s);
- инкрементальные derivative-неты с lane-Vec и клонами родителей (LOD 1.63→2.38 ms);
- branch-free uniform midpoint splitter (паритет по микробенчу);
- ленивая двоичная куча для выбора худшей ячейки (tessellate 92–108→138–166 ms);
- slab-аллокация `SpanNetArena` (микробенч split 665–671 нс против 631–696 нс,
  реальный A/B-паритет — откачено, код остался без изменений);
- деление hull-границ на точку в SS (паритет, заменено на conservative
  12-делений вариант, который дал A/B-выигрыш).

### Замечание об измерениях

Параллельная сессия периодически создаёт тяжёлые окна нагрузки (все kernel'ы
замедляются в 2–3×). Поэтому решения принимались по paired/A-B прогонам и
paired-микробенчам; в README для каждого раунда указан тип измерения.
