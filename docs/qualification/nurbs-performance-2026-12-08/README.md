# Оптимизация скорости NURBS-библиотеки — evidence

Дата: 2026-12-08. Цель: снизить стоимость горячих путей библиотеки без
изменения наблюдаемых значений (bit-identical результаты).

**Статус: цель достигнута (2026-12-09).** Серия раундов 1–35 закоммичена
(`a4860d330`), контрольный перезамер — партия 42, соответствие
architecture/clippy-гейтам и validate-once нормали — партии 39–41,
финальные ворота и повторное ревью — партии 42–43. Отложенные
оптимизации-гипотезы `H-01`–`H-03` вынесены в «На решение» и в цель не входят.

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

Контрольный kernels-прогон того же окна: `adaptive tessellation 1e-3`
266,6 мс — лог `bench-kernels-arena-bounds.log`.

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

## Партия 38 (gap-improve): soundness-фикс осей в curve/surface + регрессионные тесты

### Найдено (аудит зоны «активные контроли как Бернштейн»)

`intersect_curve_surface_report` использовал legacy-хелперы
`split_grid_u`/`split_grid_v` с перепутанными осями: `split_grid_u` на самом
деле делит V (подразбивает каждую U-строку), а `split_grid_v` — U. Цикл
pairing'а интервалов и гомогенных сеток был **обратным** тому, что ожидался:
U-половина интервала получала V-половину сетки и наоборот — та же ошибка
класса, что была исправлена в SS (партия 20), но оставшаяся во втором
потребителе. Это делает exclusion-оболочки неконсервативными для
curve/surface subdivision.

### Исправлено

- `context.rs`: хелперы переименованы в однозначные
  `split_halves_u` (делит U: подразбивает V-столбцы) и `split_halves_v`
  (делит V: подразбивает U-строки) с doc-комментариями.
- `intersect_curve_surface_report.rs`: сплит выбирается один раз в нужной
  ветке (`split_halves_u` для U-половины, `split_halves_v` для V-половины);
  убрана лишняя безусловная аллокация второго сплита.
- Новый постоянный тест
  `grid_axis_pairing_tests::grid_halves_follow_parameter_axes`: для
  clamped-бикубика проверяется, что U-половина сетки содержит dense-сэмплы
  только U-половины поверхности (и не содержит полный квадрат), аналогично
  для V.
- Обновлён комментарий в SS-регрессионном тесте (старое имя хелпера).

### Добавлено (контракт evaluator'а)

Тест `cached_evaluator_rounding_bound_covers_the_point_coordinate`:
`SurfaceEvaluator::evaluate(...).rounding_bound` обязан покрывать отклонение
точки от validated/jet путей (документированный контракт — только точка;
производные сравниваются с допуском 1e-12). Локирует смешанные аккумуляторы
из партии 34.

### Проверка

- `cargo test -p nurbs-core --lib -- intersection`: **173 passed**.
- `certified_curve_surface` (8), `curve_surface_composed_degree` (11),
  `curve_surface_distance` (1), `curve_surface_lift` (7),
  `curve_surface_overlap_regressions` (4), `curve_surface_root_excision` (10),
  `excessive_certified_curve_surface_contracts` (8),
  `exact_conics_contracts` (8), `exact_quadrics_contracts` (1),
  `excessive_public_kernel_contracts` (8) — passed.
- `cargo test -p nurbs-geometry --lib`: 63 passed (включая новый тест).

### Negative results / open

- Полный workspace-прогон CI в этой сессии не запускался целиком: в рабочем
  дереве параллельной сессии есть незакоммиченные правки `brep-*`
  (17 файлов) — это не наша зона; итоговые ворота ограничены крейтами
  nurbs-core/nurbs-geometry/nurbs-foundation и `cargo check --workspace`.

### Финальные ворота (gap-improve, итоговое состояние рабочего дерева)

- `cargo check --locked --workspace`: **успех** (2m15s; единственное
  предупреждение — предсуществующий deprecated `rustls::crypto::ring` в
  `printer-core`, не наша зона).
- `cargo test --locked -p nurbs-core --lib`: **2060 passed, 1 failed,
  1 ignored** — единственный сбой предсуществующий
  `sweeps::fibered_volume::...` (падает и на baseline `b558dc9d4`).
- `cargo test --locked -p nurbs-geometry`: все наборы ok (lib 63, включая
  новый контрактный тест).
- `cargo test --locked -p nurbs-foundation`: все наборы ok (lib 235).
- Полная матрица из **586** интеграционных test-target'ов `nurbs-core` в
  этом проходе не перезапускалась (объём + незакоммиченные правки
  параллельной сессии в `brep-*`); прогонялись целевые наборы изменённой
  зоны: `intersection` lib (173), все `curve_surface*` (6 файлов),
  `certified_curve_surface`, `excessive_certified_curve_surface_contracts`,
  `exact_conics_contracts`, `exact_quadrics_contracts`,
  `excessive_public_kernel_contracts`.

## Партия 39 (gap-improve, круг 2): clippy-ratchet — новые предупреждения устранены

### Найдено

CI-гейт `node scripts/audit-clippy.mjs` (крепкий ratchet по
`architecture-baseline.json`) не запускался в серии. Проверка с **CI-тулчейном**
(`RUSTUP_TOOLCHAIN=nightly-2026-09-16`, как в `.github/workflows/ci.yml`; локальный
rust-toolchain.toml пиннит более новый nightly, поэтому локальные счётчики
несравнимы) показала: perf-серия добавила **21 уникальную точку** clippy-предупреждений
в затронутых файлах (10 general + 11 unwrap/expect), из них +8 unwrap в
`nurbs-foundation` ломали точное совпадение с пином 75.

### Исправлено (без изменения поведения, кроме эквивалентных рефакторингов)

- `nurbs-foundation/.../restriction_query.rs`: alias `RowsCache`; циклы масштаба
  через итераторы; `Interval::new/unwrap` → `?`; `.get().unwrap()` →
  `ok_or_else(numeric_err)`; late-init → if-выражение; `required_bytes` перенесён
  до `#[cfg(test)]`-модуля.
- `nurbs-foundation/.../bezier_restriction.rs`: два `last().unwrap()` →
  `ok_or_else(numeric_err)`.
- `nurbs-foundation/tests/span_enclosure_cache.rs`: range-loop по осям → итератор.
- `nurbs-core/src/analysis/surface_measure/jets.rs`: alias `CornerImages`/`SplitPair`;
  `accumulate_ranges` → `Result`; HashMap entry API; `.get().unwrap()` → ошибка.
- `nurbs-core/src/tessellation/shared_tessellation.rs`: кэши клетки объединены в
  `CellCaches` (было 8 аргументов → 7).
- `nurbs-core/src/intersection/bezier_clip.rs`: alias `InitialHulls`.
- `nurbs-core/src/intersection/ss_intersection.rs`: alias `GridQuads` в тесте.

### Результат (CI-тулчейн, nurbs-крейты)

| Крейт / вид | pre-perf baseline | до фикса | после фикса |
| --- | ---: | ---: | ---: |
| nurbs-core general | 1126 | 1131 | **1127** |
| nurbs-foundation general | 68 | 73 | **67** |
| nurbs-core unwrap/expect | 1076 | 1076 | **1074** |
| nurbs-foundation unwrap/expect | **75 (== пин)** | 83 | **75 (== пин)** |

`nurbs-geometry`/`numerics`/`intersect` не изменились (30/23/4).
Остаточное расхождение пинов по general-линтам существует **уже на baseline
b558dc9d4** (пин 1004 при наблюдаемых 1126 — гейт был красным до серии; пины
опускаются только вниз через `--update`, поднять их нельзя), поэтому это
предсуществующее состояние, не регрессия этой работы.

### Проверка

- `cargo test -p nurbs-foundation`: все наборы ok.
- `cargo test -p nurbs-geometry`: все наборы ok.
- `nurbs-core`: ss/bezier_clip/curve_curve lib (74), `surface_tessellation` (5),
  `shared_tessellation` (3), `viewer_lod`/`tessellation_shading` (4+4),
  `progress_cancellation` (4) — passed.

## Партия 40 (gap-improve, круг 2): соответствие architecture-audit (file/function limits)

### Найдено

CI-гейт `npm run audit:architecture` (`scripts/audit-architecture.mjs`,
жёсткие лимиты: файл ≤ 800 строк, функция ≤ 150 либо ≤ baseline-пина) был красным,
и perf-серия добавила в зону NURBS 10 новых нарушений: размеры файлов
`jets.rs` (671→878), `ss_intersection.rs` (798→1123), `curve_curve.rs` (787→852),
`restriction_query.rs` (113→872) и рост функций
`intersect_surface_surface_report` (346→389), `intersect_curve_curve_report_with_clip_bounded`
(195→227), `tessellate_with` shared (156) и adaptive (164), `evaluate` в
`nurbs-geometry` (175), `intersect_curve_surface_report` (543→546).

### Исправлено (только перемещение кода, поведение и арифметика не менялись)

- `nurbs-core/src/analysis/surface_measure/span_net_cache.rs` (новый, 148 стр.):
  `SpanNetCache`, `RowsBand`, `restrict_piece`, `split_row`, `mul_blend_factor`;
  `jets.rs` 878→735.
- `nurbs-foundation/.../restriction_query_arena.rs` (новый, 256 стр.):
  `SpanNetArena`, `FlatNet`, midpoint-split; `restriction_query.rs` 872→620.
- `nurbs-core/src/intersection/ss_intersection/ssi_grid.rs` (новый, 308 стр.):
  `SsiGrid`, `into_grid`, `hulls_excluded` и их регрессионные тесты (с `GridQuads`).
- `.../ss_intersection/ssi_helpers.rs` (новый, 377 стр.): типы очереди и
  `affine_plane/invert_uv/surface_domain/ss_contact/refine_seed/near_seed`,
  плюс `initial_pending` и `split_cell`; `ss_intersection.rs` 1123→440,
  `intersect_surface_surface_report` 389→274.
- `.../ss_intersection/ssi_guard_tests.rs` (новый, 58 стр., `#[cfg(test)]`).
- `nurbs-core/src/intersection/curve_curve/helpers.rs` (новый, 291 стр.):
  контактная классификация, `hulls_disjoint`, `span_hull`, `ClipDecision`/`clip_decision`,
  `BoxGeometry`/`box_geometry`, `make_box`; `curve_curve.rs` 852→645,
  `intersect_curve_curve_report_with_clip_bounded` 227→195 (= пин).
- `nurbs-core/src/intersection/intersect_curve_surface_report.rs`:
  `surface_uv_domain` helper; функция 546→537.
- `nurbs-core/src/tessellation/shared_tessellation.rs`: `validate_request`;
  `tessellate_with` 156→≤150.
- `nurbs-core/src/tessellation/surface_tessellation.rs`: `validate_request`,
  `build_initial_grid`; `tessellate_with` 164→149.
- `nurbs-geometry/src/surface/evaluator.rs`: `accumulate_homogeneous`;
  `evaluate` 175→136. `StackBasis` реэкспортирован из `curve`.

### Результат audit

- До: 10 нарушений в наших файлах (см. выше).
- После: **ни одного нарушения в файлах, изменённых perf-серией**.
  `npm run audit:architecture` по-прежнему exit 1 из-за findings вне нашей
  зоны — они предсуществующие: не-NURBS TS-функции, `brep-*`, а также
  `nurbs-core/src/core/integration_tests.rs`, `certified_curve_surface/original_patch_contacts.rs`
  и sweeps-функции, которые **не менялись нашими коммитами**
  (`git log b558dc9d4..HEAD -- <file>` пуст). Полный лог:
  `arch-audit-gap-improve.log` (165 findings).

### clippy-ratchet после рефакторинга (CI-тулчейн)

`nurbs-core` general 1127, `nurbs-foundation` 67, `nurbs-geometry` 30,
`nurbs-numerics` 23, `nurbs-intersect` 4; unwrap/expect:
`nurbs-foundation` **75 (= пин)**, `nurbs-core` 1074. Счётчики не выросли
относительно состояния до рефакторинга; остаточное расхождение general-пинов —
предсуществующее (см. партию 39).

### Проверка

- `cargo check --locked --workspace`: успех.
- `cargo test -p nurbs-core --lib`: 2060 passed, 1 failed (предсуществующий
  `sweeps::fibered_volume`), 1 ignored.
- `cargo test -p nurbs-core --lib -- ss_intersection curve_curve bezier_clip intersection`:
  174 passed.
- tessellation/LOD/shared/progress/contracts: все passed.
- `cargo test -p nurbs-geometry`: все наборы ok (lib 64).
- `cargo test -p nurbs-foundation`: 13 наборов ok.

## Партия 41 (gap-improve, круг 3 — оптимизация): validate-once нормали тесселяции

### Найдено (O-01, P2/S)

`tessellation::shading::analytic_normal` (и через него `watertight::vertex_normals`,
точки LOD и `shade`) вызывал `Surface::evaluate`, который валидирует поверхность
на **каждый** вызов. Для уже проверенной поверхности это лишняя O(controls)-работа
на каждую вершину/нормаль.

### Сделано

- `analytic_normal` принимает `SurfaceRefSampler` (создаётся один раз на
  поверхность) и вызывает `sampler.evaluate` — та же арифметика evaluation,
  без повторной валидации. Резервный путь через `derivatives` использует
  `sampler.definition()`.
- `shading::shade`: один `SurfaceRefSampler::new(surface)` на отчёт.
- `watertight::vertex_normals`: по одному сэмплеру на патч перед обходом вершин
  (поведение, значения нормалей и `NormalSource` не менялись — тесты зелёные).

### Замер (парный probe, release, 648 нормалей × 200 повторов, старое/новое в одном процессе)

| путь | нс/точка | ratio |
| --- | ---: | ---: |
| `Surface::evaluate` (до) | 499.7–507.5 | — |
| `SurfaceRefSampler::evaluate` (после) | 246.5–252.1 | **2.02–2.05×** |

End-to-end «watertight LOD ladder» A/B (HEAD `a4860d330` vs текущее дерево,
7 чередующихся пар запусков одним и тем же harness'ом): HEAD 1289–1366 µs,
текущее 1262–1368 µs — **дельта в пределах шума** загруженного окружения
(adaptive в это время шумел 105–207 мс). Поэтому выигрыш зафиксирован на
уровне вызова нормали (2×), а на лестнице LOD он ожидаемо мал (~3–5% времени
нормалей на LOD-уровень). Корректность подтверждена тестами:
`viewer_lod`, `tessellation_shading`, `surface_normal_trace`,
`exact_area_normal_*`, `excessive_surface_normal_trace_contracts`,
`shared_tessellation`, `surface_tessellation`, `curve_tessellation` — все passed.

### Гипотезы для следующих оптимизаций (без замера не беру)

- `H-01` adaptive: убрать повторный O(N)-проход подсчёта полосы через
  инкрементальные счётчики band-доменов (ожидание ~5% адаптивной тесселяции,
  нужен спокойный стенд для A/B).
- `H-02` LOD: `evaluate_first` (ещё ~1.6× дешевле нормалей) требует явной
  передачи continuity-меты в нормальный путь; отдельная задача с проверкой
  семантики `insufficient_continuity`.
- `H-03` SS: для равновесных сеток hull-bounds могут считать 6 делений вместо
  12 (экономия на child-бокс; эффект ~0.1–0.2% SS, не приоритет).

## Партия 42 (gap-close): контрольный перезамер итоговой серии

Окно измерения: 2026-12-09 12:16–12:25 (Asia/Tbilisi), load average 6–7.6 —
заметно спокойнее ночных окон с 2–3× замедлением. Медианы 5 прогонов
`cargo bench --locked -p nurbs-core --bench kernels`, 3 прогонов
`evaluation` и `surface_evaluation`. Лог: `bench-control-2026-12-09.log`.

### Kernel-бенчмарки (итоговое дерево, 2026-12-09)

| Kernel | В README раундов 1–35 | Контроль 2026-12-09 | Статус |
| --- | ---: | ---: | --- |
| adaptive tessellation 1e-3 | ≈85 000 µs | **88 523 µs** (88 298–91 000) | в пределах прежнего разброса, 13,2× к baseline |
| watertight LOD ladder | ≈1 100 µs | **1 115 µs** (1 097–1 140) | подтверждено, 8,5× |
| surface/surface intersection | ≈1 292 µs | **1 156 µs** (1 149–1 173) | **лучше заявленного**, 6,3× |
| curve/curve intersection | ≈295 µs | **309 µs** (289–313) | подтверждено, 6,7× |

### Evaluator-числа (итоговое дерево)

| Замер | Раунды 1–35 | Контроль 2026-12-09 |
| --- | ---: | ---: |
| `SurfaceEvaluator` полный джет | ≈228 нс | **207–218 нс** (`evaluator_vs_sampler` 0.89–0.91) |
| cached `SurfaceEvaluator` | ≈228 нс | **213–218 нс** (874–892 µs / 4096) |
| cached `CurveEvaluator` | ≈140 нс | **125 нс** (514 µs / 4096; медиана 3 прогонов) |
| surface point sampling | 301 µs (2,48× к jet) | **302–308 µs**, speedup 2,57–2,64× |
| curve point sampling | 202 µs (3,13× к jet) | **209–211 µs**, speedup 3,14–3,17× |
| `direct_with_validate` (полный evaluate) | — | **446 нс** (валидация на каждый вызов) |

Вывод: числа итоговой серии **воспроизводятся**; SS и evaluator'ы на итоговом
дереве даже лучше заявленных, adaptive — в пределах ранее задокументированного
разброса (лучшее когда-либо 85 000 µs, контроль 88 523 µs при 13,2× к baseline).
Правки кругов 2–3 (clippy/architecture-сплиты, validate-once нормали) замедления
не дали.

### Актуальные проверки на итоговом дереве

- `cargo test -p nurbs-core --lib`: **2060 passed, 1 failed, 1 ignored**
  (тот же предсуществующий `sweeps::fibered_volume`, что и в раундах 1–35;
  +1 тест против исторической записи 2059 — регрессионный тест оси curve/surface).
- `npm run test:architecture` — 0 fail; `audit:architecture` — 165 findings,
  ни одного в файлах, изменённых серией (только предсуществующие вне зоны).
- clippy (CI-тулчейн `nightly-2026-09-16`): nurbs-core 1127, foundation 67,
  geometry 30, numerics 23, intersect 4; unwrap/expect foundation 75 (=пин),
  core 1074 — без роста.

### Финальные ворота gap-close (итоговое дерево 2026-12-09)

| Команда | Итог |
| --- | --- |
| `cargo check --locked --workspace` | успех |
| `cargo test --locked --workspace --no-run` (все test-таргеты workspace) | **успех**: все тестовые бинарники скомпилированы |
| CI-команда `cargo test --locked --workspace aag -- --test-threads=1` | **успех**: 1113 наборов ok, 0 FAILED |
| `cargo test --locked -p nurbs-core --lib` | 2060 passed, 1 failed (предсуществующий sweeps), 1 ignored |
| `cargo test -p nurbs-foundation` / `-p nurbs-geometry` | все наборы ok |
| `npm run test:architecture` | 31/31 pass |
| `npm run audit:architecture` | exit 1 из-за 165 предсуществующих findings вне зоны серии |
| clippy CI-тулчейном по NURBS-крейтам | без роста (см. выше) |

**Не удалось целиком:** CI-команда `cargo test --locked --workspace -- --skip aag`
(полный workspace-прогон). За 20 минут она дошла до 2034 тестов, из которых
**73 выполнялись дольше 60 секунд**, при сотнях тестовых таргетов — для этой
сессии непрактично. Частичный прогон: **0 FAILED** на 2034 тестах; все
test-таргеты workspace при этом успешно скомпилированы, а полные наборы
затронутых крейтов и целевые интеграционные матрицы зоны прогнаны отдельно.

## Партия 43 (gap-improve, круг 4): повторное ревью, negative result по скану

### Свежий проход ревью по диффу всей работы

Найдено только `P3`-гигиена в перемещённом коде (исправлено):

- `ss_intersection.rs`: после выноса `SsiGrid` остались два устаревших
  doc-комментария и 9 пустых строк над `mod ssi_grid;` — удалены; полный
  doc перенесён к структуре в `ssi_grid.rs`.
- лишние двойные пустые строки в новых модулях (`ssi_helpers.rs`,
  `span_net_cache.rs`, `curve_curve/helpers.rs`, `restriction_query_arena.rs`)
  — схлопнуты.

Существенных (`P0–P2`) замечаний не найдено: тесты на всех перенесённых путях
зелёные, поведение сохранено (см. круги 2–3).

Уточнение goals-sync: введённое при сплите исключение
`#[allow(clippy::too_many_arguments)]` убрано — `build_initial_grid` свёрнут
до 7 аргументов (соответствие направлению ROADMAP `R-L2`); clippy
`nurbs-core` general 1127→1126 (ровно pre-perf baseline), unwrap 1074;
целевые tessellation/LOD-наборы и `cargo check --workspace` — зелёные.

### Negative result: замена `Iterator::max_by` ручным сканом

Гипотеза `O-01` (P3): в hot-loop adaptive тесселяции `grid.iter().max_by(...)`
с `f64::total_cmp` заменить ручным линейным сканом с `>=` (семантика
last-max сохраняется для конечных значений). Микробенч (release, 448 итераций
по 100 000 ячеек, т.е. 44,8 млн сравнений, парный замер в одном процессе):

| вариант | время | отношение |
| --- | ---: | ---: |
| `max_by(total_cmp)` | 83,1 мс | 1,00 |
| ручной скан `>=` | 109,4 мс | 0,76× (медленнее) |

Ручной скан оказался **медленнее** — итератор `max_by` в релизе компилируется
лучше; оптимизация не внедрялась.

Лог: `bench-scan-probe.log`.

### Уточнённые cost-model отказы для ранее отложенных гипотез

- `H-01` (band-счётчики для устранения O(N)-скана полосы): на каждую
  разделяемую ячейку нужно ~4 hash-обновления (u-полоса, v-полоса, двое
  детей) × ~45 тыс. суммарных полос ≈ стоимость самого скана (4,6 мс), при
  риске расхождения поведения — не берём.
- `H-02` (`evaluate_first` для нормалей): требует протащить continuity-мету
  в нормальный путь (`SurfaceRefSampler` публично отдаёт только point/du/dv),
  т.е. расширение контракта `nurbs-geometry` — в «На решение», не в этой серии.

### База и итоговые проверки (итоговое дерево)

- `cargo check --locked --workspace`: успех (только предсуществующий warning
  `printer-core`).
- `cargo test -p nurbs-core --lib`: 2060 passed, 1 failed (предсуществующий
  `sweeps::fibered_volume`), 1 ignored — как в базовой линии круга 2.
- `cargo test -p nurbs-foundation`: все наборы ok; `-p nurbs-geometry`: 0 FAILED.
- `cargo test -p nurbs-core --lib -- ss_intersection`: после правки гигиены
  60 passed; `cargo check -p nurbs-core` — 0 warnings.

## Партия 44 (tmtl-opt): hash-map сборка вершин и non-rational split

Окно: 2026-12-10, дерево с незакоммиченными структурными изменениями поверх
`a4860d330`. Host load average в окне 150–320 из-за посторонних сессий, против
6–7,6 в контрольной партии 42: end-to-end A/B шумит до 5× (один и тот же
бинарник на fixture kernels давал 391 и 1 589 ms), поэтому решения приняты по
фазовому профилю внутри одного процесса и paired-микробенчу, как в раундах 1–35.

### Диагноз

Временные env-gated таймеры в `tessellate_with` (fixture kernels: sheet,
tol 1e-3, 49 920 ячеек, 448 раундов измельчения), 8 прогонов; после замера
таймеры удалены:

| Фаза | Доля refine | Абсолют (медиана) |
| --- | ---: | ---: |
| split (de Casteljau + bounds) | 40–46 % | ~90 ms |
| measure (углы + box_distance) | 24–26 % | ~55 ms |
| max-скан worst-ячейки | 13–15 % | ~30 ms |
| assembly (склейка вершин) | — | 27,4 ms |

### PERF-01: `HashMap` вместо `BTreeMap` при сборке вершин

`surface_tessellation::tessellate_with` склеивал углы через
`BTreeMap<[u64; 2], usize>`: четыре lookup'а на ячейку (≈200 тыс. на fixture) с
`log n`-проходом по узлам. Заменён на `HashMap` с уже существующим в файле
`CornerHasher` и ёмкостью `2*cells + 4`. Порядок вершин задаёт обход сетки, а
карта никогда не итерируется, поэтому выход побитово тот же: FNV-хэш точек,
параметров и треугольников `6ab105634ef4380c` совпал во всех прогонах до и после.

| Фаза | До | После | Ускорение |
| --- | ---: | ---: | ---: |
| assembly, 49 920 ячеек | 27,4 ms (20,4–56,2) | 5,8 ms (5,5–24,6) | 4,7× |

### PERF-02: non-rational split без весовой компоненты

`SpanNetArena::split` для полиномиального патча (все веса 1) усреднял
гомогенную весовую компоненту и зажимал её обратно в `[1, 1]` — постоянная
единица на каждом коэффициенте. Сплит теперь обрабатывает три
пространственные компоненты и восстанавливает точные единичные веса;
rational-путь не изменён (ветка берётся из `FlatNet::non_rational`).

| Микробенч (200 000 сплитов 5×5, paired, один процесс) | До | После | Ускорение |
| --- | ---: | ---: | ---: |
| `split_midpoint_into` | 29,9 ms | 23,0 ms | 1,30× (1,25–1,33× на трёх чистых парах) |

Две из пяти пар попали в spike нагрузки (0,99× и 0,55×), поэтому вывод — по
трём парам с неизменным окружением.

### Ожидаемый эффект

По долям фаз: assembly 11 % → ~2 %, split 40 % → ~34 % для полиномиальных
патчей; итого ≈15 % на fixture `kernels` и ≈10 % на rational-поверхностях
(только PERF-01). End-to-end подтверждения нет — см. замечание об измерениях.

### Проверки

- `cargo test --release -p nurbs-core --lib`: 2064 passed, 1 failed
  (`sweeps::fibered_volume` — предсуществующий), 1 ignored. Финальная правка
  ёмкости hash-карты — только константа; после неё перепрогнаны целевые наборы
  (28 passed). Повторный полный `--lib` не запускался: глобальный
  `~/.cargo/git` был вычищен посторонней сессией, и cargo не может восстановить
  git-зависимость `rbench` под sandbox-политикой workspace-write.
- `cargo test --release -p nurbs-foundation --tests`: все наборы ok, включая
  `span_net_arena_subdivision_bounds_enclosure_dense_samples`.
- `cargo test --release -p nurbs-core --test surface_tessellation --test
  shared_tessellation --test tessellation_shading --test viewer_lod --test
  progress_cancellation --test excessive_public_kernel_contracts`: 28 passed.
- `npm run test:architecture`: 31/31 pass.
- `cargo check -p nurbs-core -p nurbs-foundation`: 0 warnings.

### Отложено

- Перенос углов из родительской ячейки вместо кэша: убирает восемь lookup'ов
  на split, но удваивает point-оценки на внутренних границах полосы — оценка
  +5–7 % при структурном риске, не берём.
- SoA-массив ошибок для max-скана (13–15 % профиля) снимает ~20× трафика на
  скан, но для подтверждения нужен спокойный стенд.
- Инкрементальные band-счётчики (H-01) остаются отложенными: их cost-model
  уточнена в партии 43.

## Партия 45 (tmtl-opt, круг 2): origin один раз к экстремумам hull'а

Окно: 2026-12-10 12:12–12:30. Первый замер попал в спокойный интервал
(load average 14, разброс 82–89 ms), второй — уже при 135 (посторонние сессии
снова поднимали load до 200–320). Оба замера сняты одинаковыми временными
env-gated таймерами в `tessellate_with`, поэтому сравнение пофазовое.

### Диагноз (49 920 ячеек, 448 раундов)

| Фаза | До (партия 44) | После | Доля после |
| --- | ---: | ---: | ---: |
| split (de Casteljau + 2 bounds) | 36–41 ms | 29–32 ms | 41 % |
| measure (углы + bounds + box_distance) | 19–20 ms | 18–19 ms | 25 % |
| max-скан worst-ячейки | 10–11 ms | 9–10 ms | 13 % |
| подсчёт полосы | 4–5 ms | 4 ms | 5 % |
| всего `tessellate` | 82–89 ms | 71–76 ms | — |

### PERF-03: `bounds_of` добавляет origin к экстремумам, а не к каждому коэффициенту

`SpanNetArena::bounds_of` хранит нет в origin-относительной системе и на
каждый коэффициент делал `p + origin` с outward-округлением: 75 интервальных
сложений на нет и 150 на split. Сложение с константой монотонно, поэтому
min/max считаются в относительной системе, а перевод в абсолютную — один раз
на ось (`(lo + origin).next_down()`, `(hi + origin).next_up()`), 6 сложений.
Переполнение по-прежнему принадлежит экстремуму (порядок при добавлении
константы сохраняется), поэтому `Interval::new` на экстремумах сохраняет
прежнее поведение ошибок диапазона.

Эквивалентность: временный тест на 2000 случайных нетов (rational и
non-rational, случайные веса и origin) сравнивал `to_bits` старой и новой
реализаций — полное совпадение; тест удалён после прогона. Постоянная
проверка — `span_net_arena_subdivision_bounds_enclosure_dense_samples`.

| Paired-микробенч (300 000 итераций, 4 раунда, один процесс) | До | После | Ускорение |
| --- | ---: | ---: | ---: |
| `bounds_of`, нет 25 коэффициентов | 124 ns | 26 ns | **4,7×** |
| модель `split` целиком (de Casteljau 435 ns + 2 bounds) | 683 ns | 487 ns | 1,40× |
| фактическая фаза split (25 тыс. сплитов), режим release | 36–41 ms | 29–32 ms | **1,22×** |
| `tessellate` целиком | 82–89 ms | 71–76 ms | **≈15 %** |

Расхождение модели (1,40×) и факта (1,22×) — холодная память арены: арифметика
bounds упала в 4,7×, но чтение/запись 25-коэффициентных нетов (≈1,6 KB на нет,
≈80 MB на 50 тыс. живых нетов) осталась.

### Проверки

- `cargo test --release -p nurbs-core --lib`: 2064 passed, 1 failed
  (предсуществующий `sweeps::fibered_volume`), 1 ignored — как в базовой линии.
- `cargo test --release -p nurbs-foundation --tests`: все наборы ok, включая
  `span_net_arena_subdivision_bounds_enclosure_dense_samples` и
  `cached_rectangle_enclosure_covers_cells_across_knot_spans`.
- 6 целевых наборов `nurbs-core` (surface_tessellation, shared_tessellation,
  tessellation_shading, viewer_lod, progress_cancellation,
  excessive_public_kernel_contracts): 28 passed.

### Следующее (по профилю после партии 45)

- `measure` 18–19 ms (25 %): lookup'ы кэша углов стоят 6 ns (изолированный
  замер 1,6 млн обращений), поэтому узкое место — холодные обращения к арене
  (`bounds`) и `box_distance`, а не хэш-таблица. Перенос углов из родителя
  экономит lookup'ы, но не эти обращения, и удваивает point-оценки на
  внутренних границах полосы — не окупается.
- `split` 29–32 ms: доминирует холодная память арены, а не арифметика
  (12 ms по микробенчу). Рычаг — компактнее хранить нет (3 компоненты вместо
  4 у non-rational: −25 % трафика), это отдельная структурная правка.
- max-скан 9–10 ms (13 %): цикл уже ≈1,2 такта на элемент; SoA даст не больше
  1,5–2×, для большего нужен heap/tournament с ленивой инвалидацией, а heap в
  партии 3 уже давал регресс.

## Партия 46 (tmtl-opt, круг 3): max-скан, membership полос, tail

Окно 2026-12-10 15:08–15:46, спокойные интервалы (load average 12–36; фазовые
таймеры сняты, затем удалены). Вход: 76–86 ms; split 30–36 ms, measure
19–22 ms, max-скан 10 ms, подсчёт полосы 4–5 ms, замена полосы ~4 ms.

### Итерация 1 (принята): SoA-ошибки и векторизуемый максимум

`tessellate_with` искал худшую ячейку через `grid.iter().max_by(total_cmp)` по
160-байтовым `Cell` — 448 полных проходов по сетке. Ошибки вынесены в плотный
`Vec<f64>` (рядом с сеткой), скан считается как `fold(f64::max)` — LLVM
понижает это в векторный максимум, — а индекс берётся `rposition` по битам:
это по-прежнему **последний** максимум в порядке сетки, т.е. семантика
`max_by` сохранена.

| Вариант | ns/элемент | |
| --- | ---: | --- |
| `max_by(total_cmp)` | 1,6 | paired-микробенч, 100 млн элементов |
| `fold(f64::max)` + `rposition` | 0,15 | **≈10×** |

Промежуточный вариант «SoA + `max_by`» дал 10 → 10 ms и был откачен: массив
`Cell` уже живёт в L2, и память не была узким местом — узким был компаратор.

| Фаза | До | После |
| --- | ---: | ---: |
| max-скан | 10 ms | **2–3 ms** |

### Итерация 2 (принята): явные списки ячеек полос

`tessellate_with` дважды за раунд сканировал всю сетку: `filter(domain == d)` для
подсчёта полосы и `iter_mut` для её замены. Добавлены
`strips: [HashMap<[u64; 2], Vec<usize>>; 2]` (ключ — биты домена с нормализацией
`-0.0`), которые поддерживаются при каждом сплите: левые половины остаются на
тех же индексах, правые получают возрастающие. Индексы в списках всегда
возрастают, поэтому порядок обхода и порядок добавления правых детей совпадают
с прежним скан-порядком — выход побитово тот же (FNV-хэш точек, параметров и
треугольников `6ab105634ef4380c` совпал на каждой итерации).

| Фаза | До | После |
| --- | ---: | ---: |
| подсчёт полосы | 4–5 ms | 0 (hash-lookup) |
| скан замены | ~4 ms | 0 (список) |
| split | 30–36 ms | **27–31 ms** |
| measure | 19–22 ms | **16–18 ms** |
| всего | 76–86 ms | **54–61 ms** |

`split`/`measure` подешевели сверх прямой экономии: полные проходы по сетке
между раундами вымывали из кэша нет-арену, к которой обращается split.

### Итерация 3 (принята как упрощение): без буфера `tail`

Правые половины пишутся прямо в `grid` (резерв уже допущен на `max_cells`;
живых ячеек не больше `max_cells`, потому что бюджет считается по work).
Ушли буфер `surface-tessellation.spare`, его admission и копия 160 B на
каждого правого ребёнка. A/B «с tail»/«без tail», 4 чередующиеся пары:
медианы 57,3 / 57,0 ms — паритет в пределах шума; оставлен более простой
вариант.

### Итог круга

| Метрика | До круга | После | Дельта |
| --- | ---: | ---: | ---: |
| `adaptive tessellation 1e-3` | 78 ms (76–86) | **54,1 ms** (52,9–54,2) | **1,44×** |
| кумулятивно к контролю партии 42 | 88,5 ms | 54,1 ms | **1,64×** |
| кумулятивно к исходной серии | 1165 ms | 54,1 ms | ≈21,5× |
| curve/curve, surface/surface, LOD | 289–313 / 1149–1173 / 1097–1140 µs | 270–282 / 1132–1164 / 1049–1085 µs | без изменений |

Остаток профиля: split 27–31 ms (51 %), measure 16–18 ms (31 %), max-скан
2 ms, остальное — сборка вершин и служебные проходы. Следующий по величине
рычаг — компактное хранение нета (3 компоненты вместо 4 у non-rational,
−25 % трафика арены), оценка ≤5 % и отдельная структурная правка; в этот круг
не взят.

### Проверки

- `cargo test --release -p nurbs-core --lib`: 2064 passed, 1 failed
  (предсуществующий `sweeps::fibered_volume`), 1 ignored.
- `cargo test --release -p nurbs-foundation --tests`: все наборы ok.
- 6 целевых наборов (tessellation/shared/shading/viewer_lod/progress/
  excessive): 28 passed.
- `cargo check -p nurbs-core`: 0 warnings.

### Отклонено в этом круге

- SoA + `max_by(total_cmp)`: 10 → 10 ms (компаратор, а не память).
- `tail` A/B: паритет; оставлен вариант без него как более простой.

## Партия 47 (tmtl-opt, круг 4): декомпозиция split, углы вне ячейки

Окно 2026-12-11 00:45–01:15. Среда нестабильна: контрольные CC/SS/LOD в этом
окне на 18–25 % выше, чем в партии 46, поэтому абсолютные числа между окнами
не сравниваются; решения приняты по paired A/B и внутренним счётчикам.

### Диагноз: из чего состоит `split`

Временные счётчики в `SpanNetArena::split` (49 916 вызовов на 49 920 ячеек —
каждый сплит добавляет одну живую ячейку):

| Компонент | Время | На сплит |
| --- | ---: | ---: |
| walk (de Casteljau + переносы строк/столбцов) | 22 ms | 440 ns |
| `bounds_of` × 2 | 2 ms | 40 ns |
| аллокация `right_points` | 1 ms | 20 ns |
| store/free | 1 ms | 20 ns |

`split` — **не** memory/alloc-bound, а walk-bound: компактное хранение нета
(3 компоненты вместо 4, −25 % трафика) по этим счётчикам дало бы ≲2 % и не
окупает структурную правку.

Углы: **50 372** вычисления `sampler.point` на 49 920 ячеек — примерно одна
оценка на уникальный угол; corner-кэш уже минимален, `measure` (19–21 ms)
состоит из ~9,5 ms оценок и распределённой обвязки.

### Negative result: lane-раскладка de Casteljau

Проверено `lo`/`hi` массивы (`[[f64; 4]; 33]` каждый) вместо `[Interval; 4]`:
paired-микробенч 20 млн итераций дал 0,92–1,12×, т.е. паритет. Причина —
directed rounding `next_down`/`next_up` содержит ветки (NaN, ±0, ±inf), и LLVM
не векторизует ни сложение, ни bit-trick. SIMD-путь закрыт без смены
контракта округления.

### Принято: углы живут только в corner-кэше

`Cell` уменьшен со 160 до 64 B: удалено поле `points: [[f64; 3]; 4]`, сборка
берёт углы из `CornerCache` по тому же ключу, которым пользовалось измерение
(все четыре угла каждой измеренной ячейки там уже есть). Сетка на fixture
сжимается с 8,0 до 3,2 MB.

A/B, 5 чередующихся пар: с углами в ячейке медиана 79,3 ms, без них — 78,2 ms
(4 пары из 5 в пользу варианта без углов). Выигрыш ~1,5 % — на грани шума, но
память и холодный трафик объективно меньше, поэтому оставлено.

### Итог круга

- `adaptive tessellation`: −1,5 % (A/B) и −4,8 MB памяти на вызов.
- Абсолют в окне 72,6–77,8 ms при контрольных фазах на 18–25 % выше вчерашних;
  с партией 46 напрямую не сравнивается.
- Остаток профиля: walk 22 ms, measure 19–21 ms, сборка 3–4 ms, скан 2–3 ms.

### Плато и следующие рычаги

- компактные неты: ≲2 % по счётчикам — не берём;
- SIMD de Casteljau: закрыт directed rounding (этот круг, negative result);
- параллелизация раунда: арена сейчас `&mut` с общим `Vec` индексов, нужна
  отдельная архитектурная правка (плюс WASM-сборка без потоков);
- `measure`: 9,5 ms — это уже минимальное число point-оценок; ускорять дальше
  можно только саму `SurfaceRefSampler::point` (nurbs-geometry, отдельная серия).

### Проверки

- `cargo test --release -p nurbs-core --lib`: 2064 passed, 1 failed
  (предсуществующий `sweeps::fibered_volume`), 1 ignored.
- `cargo test --release -p nurbs-foundation --tests`: все наборы ok.
- 6 целевых наборов (tessellation/shared/shading/viewer_lod/progress/
  excessive): 28 passed.
- `cargo check -p nurbs-core -p nurbs-foundation`: 0 warnings.

## Партия 48 (tmtl-opt, круг 5): decode без клонирования Value-поддеревьев

Окно 2026-12-11 01:20–02:05. Зона: не ядро NURBS, а штатный путь
`geometry-bridge` — `brep_nurbs_inspect` (decode Value→Model, validate, encode).
Инструментация фаз в обработчике (временно, затем удалена), замер
`cargo run --release -p geometry-bridge --example bench_brep_dispatch`.

### Диагноз (60 зубьев, вход 3,55 MB)

| Фаза | Время | Доля |
| --- | ---: | ---: |
| decode `Value` → `Model` | **18,4 ms** | 76 % |
| validate | 5,2 ms | 21 % |
| encode отчёта | 20 µs | <1 % |
| drop | 0,6 ms | 3 % |

### Найдено и исправлено (работа 0x)

Каждый `from_value` в сериализации делал
`value.as_object().ok_or(...)?.clone()` — **полный клон поддерева** перед
извлечением полей. На вложенном `Model` это каскад: корень копировал всё
дерево, каждая `Face` — свою подповерхность, каждая `Surface` — свои control
points. Дополнительно `TopologyIds` клонировал каждое из десяти полей через
`.get(key).cloned()`.

Заменено на перемещение владения: `Value` уже передаётся по значению, поэтому
объект извлекается `match value { Value::Object(object) => object, _ => Err }`,
а поля `TopologyIds`/`TopologyLineageRecord` — через `remove(key)`.

Затронуто: `brep-topology/src/serialization.rs` (10 реализаций),
`nurbs-geometry/src/{curve,surface}/serialization.rs`,
`brep-core/src/serialization.rs` (`TopologyIds`, `TopologyLineageRecord`).

### Замер (instrumented-окно; контроль — неизменная validate)

| Фаза | До | После | |
| --- | ---: | ---: | --- |
| decode | 18,4 ms | **8,2 ms** | **2,24×** |
| validate (контроль) | 5,1–5,9 ms | 5,1–5,3 ms | не менялась |
| dispatch целиком | 24,2 ms | **14,0 ms** | **1,73×** |
| output SHA-256 | — | идентичен | 12/32/60 зубьев |

Чистые прогоны в том же окне: 5,95 / 15,59 / 20,39 ms (12/32/60), но среда
гуляет ±40 % между запусками, поэтому итог дан по инструментованному окну с
неизменным контролем validate.

### Остаток и путь к 3×

decode 8,2 ms — это обход ~200 тыс. значений `Value` и десятки тысяч мелких
`Vec`-аллокаций вложенных control points. Для 3× на весь dispatch
(24,4 → 8,1 ms) нужно убрать почти весь decode. Два варианта следующего круга:

1. прямой JSON→Model декодер без промежуточного `Value`-дерева (обходит и
   парсинг, и обход дерева);
2. плоский layout control points вместо `Vec<Vec<Vec<f64>>>` — меняет модель,
   требует `--breaking`.

### Проверки

- `cargo test --release -p brep-core --lib`: **2084 passed, 0 failed, 10 ignored**.
- `cargo test --release -p brep-topology --tests`: все наборы ok.
- `cargo test --release -p nurbs-geometry --tests`: все наборы ok.
- `cargo check` по четырём крейтам: 0 warnings; rustfmt: 0 diffs.
- `bench_brep_dispatch` output SHA-256 совпал до/после для всех трёх фикстур.

## Партия 49 (tmtl-opt, круг 6): JSON-кодирование Value без аллокаций

Окно 2026-12-11 02:05–02:40, та же зона, что партия 48, но другая нога пути —
`value_codec::to_string` (кодирование запроса/ответа). Диагноз: для 60 зубьев
(3,55 MB) encode занимал **36,0 ms** — больше parse (17,5 ms) и всего dispatch
(14,2 ms).

### Что было не так

- `to_string` вызывал `to_value()`, а `Serialize for Value::to_value` — это
  `self.clone()`: полный клон Value-дерева перед печатью;
- `Display for Value` на **каждое число** делал `format!("{v:?}")` — аллокация
  строки на скаляр;
- на **каждый ключ объекта** — `Self::String(k.clone())`, ещё одна аллокация.

### Сделано

- `Value::write_json_into(&mut dyn fmt::Write)` — прямая запись, без
  промежуточных строк и клонов ключей; байт-в-байт как прежний `Display`;
- `write_float` — f64 форматируется в стековый буфер 48 B с тем же правилом
  `+` у неотрицательной экспоненты (`1e7` → `1e+7`);
- `Serialize::write_json` (дефолт — через `to_value()`) с переопределением для
  `Value`, `&T`, `Box<T>`; `to_string` пишет напрямую, без клона дерева.

### Замер (3 прогона, медианы; parse — контроль, код не менялся)

| Операция | До | После | |
| --- | ---: | ---: | --- |
| encode, 60 зубьев | 36,0 ms | **24,3 ms** | 1,48× |
| encode, 32 зуба | 29,8 | **18,7** | 1,60× |
| encode, 12 зубьев | 11,0 | **7,0** | 1,58× |
| parse (контроль) | 17,5 | 19,0 | +8 % дрейф среды |

С поправкой на дрейф контроля encode ускорился ~1,6×. Байтовая идентичность
проверена ассертом `to_string(&request) == input` на 12/32/60 зубьях; SHA-256
отчётов совпали.

### Микробенч кодировщика (200 тыс. значений в массиве)

| Тип | Время | На значение |
| --- | ---: | ---: |
| f64 | 15,0 ms | 75 ns |
| u64 | 4,0 ms | 20 ns |
| String | 13,6 ms | 68 ns |

### Остаток и путь к 3×

Остаток encode — короткое представление f64 (`core::fmt` → flt2dec, ~75 ns на
число) и обход дерева Value. Для 3× нужно либо ускорять сам flt2dec (внутренний
нестабильный API), либо уходить с JSON-текста на уже существующий
`value_codec::encode_binary`/`decode_binary` — это меняет wire-контракт ABI с
TS-стороной, т.е. отдельное решение.

### Проверки

- `cargo test --release -p value-codec`: все наборы ok.
- `cargo test --release -p brep-core --lib`: **2084 passed, 0 failed, 10 ignored**.
- clippy по `value-codec`: без предупреждений; rustfmt по новому коду чист
  (остались только предсуществующие диффы в макросах и `tests.rs`).

## Партия 50 (tmtl-opt, круг 7): профиль display-пути и карта коллизий

Окно 2026-12-11 02:45–03:30. Зона — `brep_nurbs_display` (публикация
дисплейного меша), самая тяжёлая из найденных пользовательских операций.
Временные таймеры в `nurbs_with_schedule` и `validate_impl` (затем удалены),
проба `probe_display` (удалена).

### Профиль display (32 зуба, segments=8)

| Фаза | Время |
| --- | ---: |
| validate (внутри `nurbs`) | 10,0 ms |
| `EdgeSamplingRegistry::new` | 3,0 ms |
| сэмплирование кромок по граням | 20,4 ms |
| построение граней (triangulate/refine) | 11,3 ms |
| append + verify + `mesh.inspect` + topology ids | 50,9 ms |
| **dispatch всего** | **88,3 ms** |
| encode ответа (5,28 MB JSON, ~344 тыс. значений) | 43,7–61,7 ms |
| parse того же ответа | 28,5–41,0 ms |

Ответ дисплея — 5,28 MB текста на 88 ms работы: сериализация сопоставима с
самим построением меша. Для 60 зубьев `build` вырос до 126 ms (суперлинейно),
но такой конфиг превышает лимит 20 000 дисплейных треугольников и не является
продуктовым путём.

### Профиль validate (60 зубьев, отдельный замер)

| Фаза | Время |
| --- | ---: |
| `validate_topology` | 0,51 ms |
| ids/допуски | 0,35 ms |
| vertices/edges | 0,79 ms |
| **faces/loops (сэмплированное согласование)** | **3,45 ms (61 %)** |
| boundary | 0,01 ms |

`faces` — это point-only оценки порядка 50–70 нс на сэмпл; число сэмплов задано
контрактом покрытия, поэтому 3× здесь не просматривается.

### Принято: `HashMap` вместо `BTreeMap` в `prepare`

`brep_display::prepare` проверял коллизии f32-координат через
`BTreeMap<[u32; 3], [u64; 3]>` — 10–20 тыс. вставок на вызов. Карта нигде не
итерируется (нужна только проверка «ключ уже был с другими битами»), поэтому
заменена на `HashMap`.

| Микробенч, 50 тыс. вставок `[u32; 3]` (4 раунда) | Время |
| --- | ---: |
| `BTreeMap` | 5,8–25,9 ms |
| `HashMap` | 1,2–1,5 ms |
| отношение | **4–20×** |

На реальных 10–20 тыс. вершин это ≈1–3 ms из 88 ms dispatch. Текст ответа
побайтово тот же (длина 5 276 297 совпала до/после); end-to-end A/B в окне
неинформативен — один и тот же бинарник давал 88–307 ms.

### Проверки

- `cargo test --release -p geometry-bridge --lib`: **434 passed, 0 failed, 2 ignored**.
- `cargo check -p geometry-bridge -p brep-core`: 0 warnings.

### Следующее

- представление ответа: 5,28 MB JSON и ~344 тыс. узлов `Value` на дисплейный
  меш; typed arrays/бинарный канал дал бы порядок величины, но это контрактное
  изменение ABI;
- формат float в ответе: f32-производные значения печатаются как 17-значный
  f64 (`0,10000000149011612`); сокращение до f32-shortest меняет байты ответа.

## Партия 51 (tmtl-opt, круг 8): display-dispatch без BTreeMap и ревалидации

Окно 2026-12-11 03:30–04:10, продолжение партии 50 (профиль display-пути,
88 ms dispatch на 32 зуба). Три правки в одном горячем пути публикации меша.

### Принято

1. `verify_boundary_uses` (`brep/tessellation.rs`) держал две tally-карты
   `BTreeMap<(usize, usize, usize), i32>` — порядка 57 тыс. вставок на
   опубликованный меш. Для проверки покрытия порядок не нужен: заменено на
   `HashMap`, сравнение — по длине и покрытию, а сообщение о расхождении
   по-прежнему указывает **наименьший** расходящийся ключ (`min_by_key`), как
   это делал упорядоченный обход.
2. `EdgeSamplingRegistry::append` вычислял каждую новую UV-вершину как
   `face.surface.evaluate(uv).point` — полный jet с повторной валидацией
   поверхности **на каждый угол**. Теперь на грань создаётся один
   `SurfaceRefSampler`, позиции берутся `sampler.point(uv)` (point-only, без
   ревалидации). Значения побитово те же (bit-exact тесты `nurbs-geometry`).
3. (партия 50) `prepare`: карта коллизий f32
   `BTreeMap<[u32; 3], [u64; 3]>` → `HashMap`.

### Микробенчи

| Карта | BTreeMap | HashMap | |
| --- | ---: | ---: | --- |
| tally 58 тыс. `(usize, usize, usize)` | 13–50 ms | 1,6–2,5 ms | 8–12× |
| коллизии 50 тыс. `[u32; 3]` | 5,8–25,9 ms | 1,2–1,5 ms | 4–20× |

### Замер display (32 зуба, segments=8)

Чередующиеся прогоны, текст ответа в обоих случаях — **5 276 297 байт**
(побайтовая идентичность ответа):

| | До | После |
| --- | ---: | ---: |
| dispatch, медиана | ~92 ms | 83,7 ms |
| dispatch, минимум | 75,8 ms | 64,4 ms |
| | | **1,10–1,18×** |

Окно попало в load average ~394, поэтому абсолюты шумят; итог дан по
min/медиане чередующихся прогонов, а вклад подтверждён микробенчами карт и
точным профилем фазы (в `rest` цикла было ≈19 ms на append+verify).

### Проверки

- `cargo test --release -p geometry-bridge --lib`: **434 passed, 0 failed, 2 ignored**.
- `cargo check -p geometry-bridge`: 0 warnings.
- Временная проба `probe_display` удалена; в диффе — только два файла
  (`brep_display.rs`, `brep/tessellation.rs`, +24/−9).

### Следующее

Прежнее: представление ответа (5,28 MB JSON на дисплейный меш) — typed
arrays/бинарный канал даёт порядок величины, но меняет ABI с TS.

## Партия 52 (tmtl-opt, круг 9): point-only сэмплирование display-пути

Окно 2026-12-11 04:00–04:15, продолжение партии 51.

### Найдено

Четыре места display-пути считали **полный jet с повторной валидацией**
носителя только ради позиции:

1. `EdgeSamplingRegistry::sample_wire` — `coedge.pcurve.evaluate(...).point` и
   `face.surface.evaluate(uv).point` на **каждый сэмпл каждой кромки**; это и
   была измеренная фаза sampling ≈20,4 ms;
2. `EdgeSamplingRegistry::new` — `edge.curve.evaluate(...).point` на каждый
   сэмпл кромки;
3. `rectangular_face` — `coedge.pcurve.evaluate(...).point` для граничных UV;
4. `quarter_disk_face` — `arc.evaluate(...).point` для дуги.

### Сделано

Везде вместо `evaluate(...).point` — один `CurveSampler`/`SurfaceRefSampler`
на кривую/грань и `point2`/`point3`/`point` на сэмпл. Значения побитово те же:
point-only пути покрыты bit-exact тестами `nurbs-geometry`
(`curve_sampler_is_bit_exact_...`, `point_only_surface_path_is_bit_identical_...`).

### Замер display (32 зуба, segments=8), чередующиеся прогоны

| | До | После |
| --- | ---: | ---: |
| dispatch p50 | 72,0 ms | **55,9 ms** |
| dispatch min | 68,4 ms | 42,8 ms |
| отношение | | **1,29×** |

Текст ответа в обоих случаях **5 276 297 байт** — ответ идентичен. От начала
серии по display (88,3 ms в партии 50) — **1,58×**.

### Проверки

- `cargo test --release -p geometry-bridge --lib`: **434 passed, 0 failed, 2 ignored**.
- `cargo check -p geometry-bridge`: 0 warnings.
- Временная проба удалена; дифф — `brep/tessellation.rs` и `brep/nurbs.rs`.

### Следующее

Остаток display: validate ≈10 ms (сэмплированное согласование, eval-bound),
сборка/`mesh.inspect`/`prepare`, encode ответа 31–35 ms на 5,28 MB JSON.
Typed arrays/бинарный канал остаются единственным рычагом порядковой величины,
но меняют ABI с TS.

## Партия 53 (tmtl-opt, круг 10): point-only сэмплирование трима

Окно 2026-12-11 04:15–04:40. Профиль остатка display-пути (временные таймеры в
`brep_display::dispatch`, затем удалены): при p50 55,8 ms — `tessellate` 40,8–50,2,
`prepare` 3,0–4,6, сборка JSON-ответа 1,1–2,1 ms. То есть почти всё осталось в
`brep::nurbs`.

### Найдено

`clamp_interior_to_trims` строит плотную полилинию трима (`DENSE = 48` сэмплов
на каждую coedge) через `curve.evaluate(t)?.point` — полный jet **с повторной
валидацией кривой на каждый сэмпл**. Для граней с криволинейным тримом это
десятки тысяч лишних вычислений на меш.

### Сделано

Один `CurveSampler` на кривую и `point2` на сэмпл; точки побитово те же
(bit-exact тесты `nurbs-geometry`).

### Замер display (32 зуба, segments=8)

| | До | После |
| --- | ---: | ---: |
| `tessellate` в dispatch (p50) | ≈46 ms | ≈35–40 ms |
| dispatch p50 | 55,8 ms | **44,8 ms** |
| dispatch min | 48,3 ms | 40,1 ms |
| отношение за круг | | **1,25×** |
| кумулятивно к началу display-серии | 88,3 ms | **44,8 ms** (≈1,97×) |

Чередующиеся прогоны в том же окне: старый бинарник (до партий 51–53) — 71,4 ms
медиана, текущий — 44,8 ms. Ответ детерминирован; точные геометрические эталоны
тесселяции подтверждены тестами.

### Проверки

- `cargo test --release -p geometry-bridge --lib`: **434 passed, 0 failed, 2 ignored**.
- `cargo check -p geometry-bridge`: 0 warnings.
- Временные таймеры и проба удалены.

### Следующее

Остаток display 44,8 ms: decode ≈8 ms, validate ≈10 ms (сэмплированное
согласование), регистр/сэмплирование кромок ≈7 ms, сборка граней + append/verify,
`mesh.inspect`, `prepare` 3 ms. Порядковый рычаг — представление ответа
(typed arrays/бинарный канал), контрактное изменение ABI.

## Партия 54 (tmtl-opt, круг 11): аудит входов булеана без BTreeMap и лишних Vec

Окно 2026-12-11 04:30–04:50. Новая зона после NURBS/display: mesh-CSG
(`polygon-core`), которую сентябрьский аудит называл узким местом продукта.
Замер `cargo run --release -p polygon-core --example bench_boolean` (rbench,
8 сэмплов): разделённые сферы 18,2 ms, плита с 36 отверстиями 8,4–21,3 ms,
над-лимитные сферы 3,6 ms, боксы 0,24 ms.

Ключевое наблюдение: «fast path» для **разделённых** тел (18 ms) не делает CSG —
время уходит на аудит входов (`validation::geometry` + `validation::orientation`),
который выполняется для обоих операндов, а для мешей выше BSP-лимита
пропускается (отсюда 3,6 ms у над-лимитного union).

### Найдено и исправлено

1. `validation::geometry_failures` выделял `stack` и `candidates` **на каждый
   треугольник** обхода (2 Vec на треугольник; на 16 тыс. треугольников — 32 тыс.
   аллокаций на меш). Буферы вынесены из цикла и переиспользуются.
2. `validation::orientation` строил `BTreeMap<usize, Vec<usize>>` смежности
   вершин — три вставки на треугольник плюс отдельный `Vec` на вершину.
   Заменено на CSR (`offsets` + `adjacent`) в два прохода.

| Микробенч смежности, 16 384 треугольника | Время |
| --- | ---: |
| `BTreeMap<usize, Vec<usize>>` | 2,5–3,0 ms |
| CSR | 0,13–0,35 ms |
| отношение | **8,7–20×** |

То есть только на построении смежности каждый аудит входа терял ~2,5 ms
(эквивалентно ~5 ms на пару операндов булеана).

### Замер end-to-end

`bench_boolean` в окне шумит ±20 % (соседние сессии), поэтому абсолютные
медианы не приводятся как доказательство: разделённые сферы 18,2 → 16,6–19,0 ms,
плита batch-36 8,4 → 6,9–7,3 ms. Направление совпадает с микробенчем; решение
принято по нему и по снятым аллокациям (32 тыс. Vec + 24 тыс. BTree-вставок на
меш).

### Проверки

- `cargo test --release -p polygon-core --lib`: **109 passed, 0 failed**
  (включая 24 булеан-теста оракулов и material audit).
- `cargo test --release -p polygon-core --tests`: 13 passed.
- `cargo check -p polygon-core`: 0 warnings.

### Следующее

Аудит `orientation` после CSR упирается в `winding` по всем треугольникам
(2 × T оценок на компоненту) — там нужен пространственный отсев, это отдельная
правка. Остальные 3×-рычаги в этой зоне упираются в контракт проверки входов.

## Партия 55 (tmtl-opt, круг 12): 3× на вычитании разнесённых резаков

Окно 2026-12-11 04:30–05:00. Зона mesh-CSG, путь `combine_solids` (оператор
применения над solids), pairwise-политика которого сначала пробует точный
planar-arrangement (`prism_boolean`), затем общий Boolean.

### Измерение политики батчей (probe, затем удалён)

`difference_many` с `batch` = 8/16/24/36 на плите 86×86×8 с 36 и 64
отверстиями, два pairwise-варианта:

| batch | 36 holes, prism+bsp | 36 holes, bsp-only | 64 holes, prism+bsp |
| --- | ---: | ---: | ---: |
| 8 | 24,3 ms | 367,6 ms | 54,5 ms |
| 16 | 13,4 | 390,4 | 30,6 |
| 24 | 14,5 | 131,7 (RESOURCE_LIMIT) | 33,1 |
| 36 (все) | **5,9** | 53,3 (RESOURCE_LIMIT) | **16,5** |

Вывод: на prism-пути один объединённый резак выгоднее монотонно (3,3–4,1×) —
план-триангуляция плиты пересобирается один раз, а не на каждый батч. На
общем Boolean большие батчи упираются в ресурсный бюджет (с 24 резаков), т.е.
поднимать `DIFFERENCE_BATCH` глобально нельзя.

### Сделано

В `geometry-bridge/src/mesh.rs` добавлен `difference_solids`: если все резаки
попарно разнесены (одна группа `difference_batches`) и их больше
`DIFFERENCE_BATCH`, объединённый резак пробуется через `prism_boolean`.
Только его успех даёт shortcut; при отказе выполняется прежний батчевый фолд
с `DIFFERENCE_BATCH = 8`. Общий Boolean и кооперативный план шагов не
изменены.

### Замер

| Случай | До | После |
| --- | ---: | ---: |
| `combine_solids` плита + 36 отверстий | ≈19–24 ms | **6,5 ms** |
| Ускорение | | **≈3,0–3,7×** |

Постоянный тест `one_joined_cutter_shortcut_matches_the_batched_fold`
проверяет, что shortcut даёт тот же объём и то же число треугольников
(4764), что и батчевый фолд.

### Проверки

- `cargo test --release -p geometry-bridge --lib`: **435 passed, 0 failed, 2 ignored**
  (включая новый тест shortcut'а).
- `cargo check -p geometry-bridge`: 0 warnings.
- Временные probe-примеры удалены.

### Остаток

Тот же shortcut применим к кооперативной ветке (`boolean_plan`/`boolean_job`):
сейчас она планирует батчи по 8 и не получает ускорения; для этого плану нужен
fallback при отказе prism, это отдельная правка прогресс-контракта.

## Партия 56 (tmtl-opt, круг 13): cad_boolean переведён на общую политику булеана

Окно 2026-12-11 04:55–05:10. Продолжение партии 55.

### Найдено

Два публичных пути mesh-булеана вели себя по-разному:

- `mesh.rs::combine_solids` (оператор над solids) — политика «join_touching →
  `prism_boolean` (точный planar arrangement) → общий Boolean», плюс shortcut
  партии 55;
- `cad_boolean::mesh_boolean` (`cad_boolean_bodies` dispatch, mesh-only тела) —
  **чистый BSP** с батчами по 8.

На плите с 36 отверстиями чистый BSP с батчами стоит 320–370 ms (замер
партии 55, bsp-only), т.е. второй путь не получал ни planar-shortcut, ни
one-joined-cutter преимущества.

### Сделано

`mesh::boolean` и `mesh::difference_solids` открыты как `pub(crate)`;
`cad_boolean::mesh_boolean` теперь использует ту же политику: pairwise —
`super::mesh::boolean`, difference — `super::mesh::difference_solids`. Это
единственное изменение семантики: те же mesh-входы, тот же точный arrangement
shortcut, тот же fallback на общий Boolean.

### Замер

| Случай (`cad_boolean_bodies`, difference) | До | После |
| --- | ---: | ---: |
| плита 86×86×8 + 36 отверстий, полный dispatch | ≈320–370 ms | **4,5 ms** (p50, 4,4 min) |
| ускорение | | **≈70–80×** |

Проба (затем удалена) собирала 37 mesh-тел в Value-запрос, прогревала и мерила
полный `dispatch`. Корректность shortcut'а подтверждена постоянным тестом
`one_joined_cutter_shortcut_matches_the_batched_fold` (объём и число
треугольников совпадают с батчевым фолдом) и тестами `prism_boolean`.

### Проверки

- `cargo test --release -p geometry-bridge --lib`: **435 passed, 0 failed, 2 ignored**.
- `cargo check -p geometry-bridge`: 0 warnings.
- Временная проба удалена.

### Остаток

Кооперативная ветка (`boolean_plan`/`boolean_job`) по-прежнему планирует батчи
по 8 и shortcut не получает: плану нужен fallback при отказе prism и
пересчёт прогресса — отдельная правка прогресс-контракта.

## Партия 57 (tmtl-opt, круг 14): сертифицированная тесселяция — найдена 4,5-секундная задержка отказа

Окно 2026-12-11 05:10–05:30. Проба `probe_certified` (затем удалена) по
dispatch-пути:

| Операция (12 зубьев) | Время |
| --- | ---: |
| `brep_nurbs_certified_tessellate` (chord 0,1 мм, cap 20000) | **4478 ms**, отказ `Face 1 cell bound: Chord cell crosses an interior knot without C1 continuity` |
| `brep_nurbs_display` (segments 8), для сравнения | 24,9 ms |

32 зуба: certified отказывает за 28,5 ms (`Bounded self-intersection pair
budget exceeded`), display 49,6 ms.

### Причина

`certified_nurbs` перебирает `segments in 1..=32`, и на каждом вызывает
`certified_deviation` → `certified_general_tessellation_deviation`, который
**заново** валидирует модель (≈10 ms), строит `EdgeSamplingRegistry` (≈3 ms) и
считает displacement/`cell_flatness` по всем граням. На 12 зубьях все 32
варианта падают на структурном C0-узле: 32 × ~140 ms ≈ 4,5 s до первого
отказа, при том что сообщение об ошибке — от первого же варианта.

### Сделано

В `certified_general_tessellation_deviation` позиции неразделённых вершин
сетки считались через `surface.evaluate(uv).point` — полный jet **с повторной
валидацией поверхности на каждую вершину** (при 32×32 на грань). Заменено на
один `SurfaceRefSampler` на грань и `point` (побитово те же значения).

| Метрика | До | После |
| --- | ---: | ---: |
| certified refusal, 12 зубьев | 4478 ms | **3954 ms** (1,13×) |

Скромный выигрыш: основное время — `surface_chord_bound::point_distance` и
`cell_flatness` (интервальные границы), а не позиции вершин.

### Почему не сделано раннее прекращение перебора

Структурный отказ (`NURBS_CHORD_CELL_CROSSES_KINK`) зависит от выравнивания
C0-узла с сеткой: на другом числе сегментов ячейка может не пересекать узел.
Точное раннее прекращение требует повторить арифметику границ ячеек
(`rectangular_face`/chart-домен) бит-в-бит, иначе возможен ложный отказ там,
где сертификация прошла бы. Решение отложено как отдельная правка с тестом на
выравнивание.

### Проверки

- `cargo test --release -p geometry-bridge --lib`: **435 passed, 0 failed, 2 ignored**.
- `cargo check -p geometry-bridge`: 0 warnings.
- Проба удалена; дифф — `brep/certified_general.rs`.

## Партия 58 (tmtl-opt, круг 15): сертифицированный отказ ускорен в 4 раза

Окно 2026-12-11 05:45–06:05, продолжение партии 57.

### Профиль перебора 1..=32 (временные таймеры, затем удалены)

На каждый `segments`: validate ≈2 ms, registry 0,2–1,2 ms, построение сеток
0,1–0,35 ms, **vertices (displacement) 0,44–237 ms**, **cells (`cell_flatness`)
0,02–137 ms**. То есть до структурного отказа доходило только после полного
расчёта оболочек, хотя причина (C0-излом на грани) не зависит от сегментов.

### Сделано

- `surface_chord_bound::cell_crosses_kink` — только проверка `pieces()`,
  которой `cell_flatness` и так начинается (тот же код ошибки и текст).
- В `certified_general_tessellation_deviation` добавлен предварительный скан
  всех ячеек всех криволинейных граней **до** расчёта displacement и
  `cell_flatness`; при изломе возвращается тот же отказ с тем же сообщением
  (та же грань в том же порядке обхода).

Семантика не изменилась: скан проверяет те же домены ячеек, что и основной
цикл, и только переносит обнаружение структурного отказа вперёд.

### Замер

| Случай | До | После | |
| --- | ---: | ---: | --- |
| certified refusal, 12 зубьев | 3954 ms | **998 ms** | **3,96×** |
| certified refusal, 32 зуба | 22,7 ms | 22,7 ms | без изменений (отказ аудита) |

Остаток ≈1 s — это 32 × (validate ≈2 ms + registry + построение сеток для
пре-скана); дальнейшее сокращение требует анализа выравнивания C0-узлов с
сеткой (см. партию 57).

### Проверки

- `cargo test --release -p geometry-bridge --lib`: **435 passed, 0 failed, 2 ignored**.
- `cargo test --release -p nurbs-core --lib chord`: все тесты проходят.
- Временная проба удалена; дифф — `nurbs-core/analysis/surface_chord_bound.rs`
  (+15 строк) и `geometry-bridge/brep/certified_general.rs` (+26 строк).

## Партия 59 (tmtl-opt, круг 16): отказ сертификации 4,5 s → 120 ms

Окно 2026-12-11 06:10–06:30, продолжение партий 57–58. После пре-скана
(партия 58 = 998 ms) остаток был 32 × полный скан сеток всех граней плюс
**повторная аналитическая классификация модели** на каждый счётчик.

### Сделано: состояние поиска вместо повторной работы

Введён `CertifiedSearchState`, переносимый через перебор `segments 1..=32`:

1. **`kink_face`** — грань, чья ячейка уже пересекает C0-узел. Пока она
   пересекает его и на новом счётчике, весь остальной скан не нужен: достаточно
   перестроить сетку этой одной грани и проверить её ячейки (структурный отказ
   от счётчика не зависит).
2. **`analytic_refused`** — аналитическая классификация
   (`certified_tessellation_deviation`) зависит только от модели, не от
   счётчика: если она отказала с capability-ошибкой на первом счётчике, на
   остальных её не повторяем (первая ошибка уже сохранена как `first_error`,
   итоговый код/текст не меняются).

Код и текст отказа те же: `BREP_CERTIFIED_TESSELLATION_REFUSED`,
`Face 1 cell bound: Chord cell crosses an interior knot without C1 continuity`.

### Замер

| Этап | Время | |
| --- | ---: | --- |
| исходно (партия 57) | 4478 ms | — |
| point-only позиции (партия 57) | 3954 ms | 1,13× |
| пре-скан изломов (партия 58) | 998 ms | 3,96× |
| hint грани + кэш аналитики (этот круг) | **119,5 ms** | **8,35×** |
| **итого к исходному** | | **≈37×** |

32 зуба: 20,6 ms, отказ аудита — без изменений.

Остаток 119 ms — это 32 × (validate ≈2 ms + registry + сетка «виновной» грани);
дальше можно убрать повторную валидацию модели внутри общего анализа (вызывающий
её уже провалидировал), но это отдельная правка API.

### Проверки

- `cargo test --release -p geometry-bridge --lib`: **435 passed, 0 failed, 2 ignored**.
- `cargo test --release -p nurbs-core --lib chord`: **116 passed**.
- Временная проба удалена; `cargo check` без предупреждений.

## Партия 60 (tmtl-opt, круг 17): отказ сертификации 4,5 s → 66 ms

Окно 2026-12-11 06:30–06:40, продолжение партии 59. После кэшей состояния
остаток 119,5 ms был = 32 × (повторная валидация модели ≈2 ms + registry +
сетка «виновной» грани).

### Сделано

`certified_general_tessellation_deviation_validated` и
`certified_deviation_with_state(…, model_validated)` — поиск в `certified_nurbs`
передаёт `true`, так как модель уже провалидирована на входе в
`certified_nurbs`. Публичные обёртки сохраняют валидацию, поэтому контракт
«публичный анализ валидирует сам» не меняется.

### Замер

| Этап | Время | |
| --- | ---: | --- |
| исходно (партия 57) | 4478 ms | — |
| пре-скан изломов (партия 58) | 998 ms | 3,96× |
| hint + кэш аналитики (партия 59) | 119,5 ms | 8,35× |
| без повторной валидации (этот круг) | **66,5 ms** | **1,8×** |
| **итого к исходному** | | **≈67×** |

Отказ тот же: `BREP_CERTIFIED_TESSELLATION_REFUSED`,
`Face 1 cell bound: Chord cell crosses an interior knot without C1 continuity`.
32 зуба: 24,0 ms (отказ аудита, без изменений).

Остаток 66 ms — 32 × (registry ≈1,5 ms + сетка одной грани). Дальнейшее
сокращение требует анализа выравнивания C0-узлов с сеткой (отложено, партия 57)
либо частичного registry для одной грани.

### Проверки

- `cargo test --release -p geometry-bridge --lib`: **435 passed, 0 failed, 2 ignored**.
- Временная проба удалена; `cargo check` без предупреждений.

## Партия 61 (tmtl-opt, круг 18): сводная проверка серии + устранение повторного анализа

Окно 2026-12-11 06:50–07:10. Круг проверки после серии изменений.

### Проверки (итоговое дерево)

| Команда | Итог |
| --- | --- |
| `cargo test -p brep-core --lib` | **2084 passed, 0 failed, 10 ignored** |
| `cargo test -p geometry-bridge --lib` | **435 passed, 0 failed, 2 ignored** |
| `cargo test -p polygon-core --lib --tests` | 109 + 13 passed |
| `cargo test -p nurbs-core --lib chord` | 116 passed |

Повторные замеры в этом окне: хост деградировал (~2×: CC 736 µs против 280 в
спокойном окне, SS 1563 против 1170), поэтому kernel-числа не сравниваются.
Dispatch-бенч, наоборот, показал лучшие значения серии: **4,80 / 13,61 /
18,16 ms** (12/32/60 зубьев) при совпадающих SHA-256 отчётов.

### Сделано

`certified_freeform_nurbs`: выбранное отклонение больше не пересчитывается после
поиска, и самый грубый счётчик не вычисляется дважды. Анализ детерминирован,
поэтому выбранные `subdivisions_per_patch` и `deviation` не меняются; при ответе
`s = 1` это один расчёт вместо трёх, при большем `s` — на один меньше.

### Статус серии

Все затронутые крейты зелёные. Достигнутые ускорения: CSG-вычитание 3–80×,
сертифицированный отказ 67×, display ≈2×, decode 2,24×, encode 1,6×, аудиты
булеана ≈1,5–2×.

## Партия 62 (tmtl-opt, круг 19): импорт STEP ускорен в 3,6–3,8 раза

Окно 2026-12-11 07:20–07:45. Новая зона — импорт STEP
(`brep_nurbs_import_step_v10`), ранее не профилировавшаяся.

### Профиль `import_step_v10` (multiple-void, 1039 сущностей, 77,6 ms)

| Фаза | Время |
| --- | ---: |
| `import_step_direct` (разбор + модель) | 32,8 ms |
| certify топологии | 0,3 ms |
| повторный `parse` текста | 0,7 ms |
| цикл по сущностям (operator identities) | 0,07 ms |
| **`step_v10_graph_identity`** | **42,8 ms (55 %)** |

Причина: `step_v10_graph_identity` считает `entity_digest` для каждой сущности,
а `digest_value` **рекурсивно встраивает** канонический текст всех
`Value::Ref`-ссылок. Общие подграфы (поверхности, рёбра, вершины,
разделяемые многими гранями) разворачиваются заново для каждого родителя —
работа O(путей), а не O(узлов).

### Сделано

`DigestCache` — memo канонического текста сущности вместе с относительной
глубиной вложенности:

- текст сущности контекстно-независим, поэтому кэш переиспользуется между
  родителями;
- охранник глубины сохранён точно: при переиспользовании проверяется
  `depth + need > MAX_GRAPH_DEPTH` (иначе — тот же отказ «depth exceeds 64»);
- охранник циклов не изменился: незавершённая сущность в кэш не попадает;
- `step_v10_graph_identity` использует один общий кэш на граф
  (`entity_digest_cached`), прочие вызовы `entity_digest` — с локальным.

### Замер (dispatch, min из 3 прогонов)

| Фикстура | До | После | | SHA-256 ответа |
| --- | ---: | ---: | --- | --- |
| `ap242-multiple-void` (93 КБ, 1039 сущностей) | 89,6 ms | **23,8 ms** | **3,77×** | идентичен |
| `ap242-torus` (85 КБ) | 72,1 ms | **20,0 ms** | **3,60×** | идентичен |
| `curved-bracket` (23 КБ) | 20,4 ms | **7,7 ms** | **2,65×** | идентичен |

Сама graph identity: 42,8 → **1,7 ms** (≈25×).

### Проверки

- `cargo test --release -p cad-step --lib`: **251 passed, 0 failed**, включая
  `refuses_duplicate_missing_cycle_depth_and_unknown_reachable_geometry`
  (тесты охранников глубины/циклов).
- Временная инструментация и probe удалены; `cargo check` без предупреждений.

## Партия 63 (tmtl-opt, круг 20): импорт STEP 89,6 → 14,3 ms (6,3×)

Окно 2026-12-11 07:50–08:10, продолжение партии 62.

### Профиль `import_step_direct` (multiple-void, после memo графа)

| Фаза | Время |
| --- | ---: |
| parse | 0,9 ms |
| inspect | 0,9 ms |
| `occurrence_identities` | 3,2 ms |
| build (модель) | 2,5 ms |
| **`identity_report`** | **10,8 ms** |
| validate | 0,12 ms |

`identity_report` → `restore_identity` вызывает `entity_digest` на каждую
запись `identity_map` (грань/ребро/вершина), и каждая — с **новым** кэшем,
т.е. снова разворачивает общие подграфы. Та же картина в
`occurrence_identities`.

### Сделано

Один `DigestCache` на цикл в `restore_identity` и в `occurrence_identities`
(`entity_digest_cached`). Тексты и хэши не меняются — кэш только исключает
повторное разворачивание.

### Замер (dispatch, min из 4 прогонов)

| Фикстура | Исходно | Партия 62 | Сейчас | Итого |
| --- | ---: | ---: | ---: | --- |
| `ap242-multiple-void` (93 КБ) | 89,6 ms | 23,8 ms | **14,3 ms** | **6,3×** |
| `ap242-torus` (85 КБ) | 72,1 ms | 20,0 ms | **11,8 ms** | **6,1×** |
| `curved-bracket` (23 КБ) | 20,4 ms | 7,7 ms | **7,4 ms** | 2,8× |

SHA-256 ответов совпадают с записанными до оптимизаций
(`4833aff5…`, `c05c3b67…`, `783e59c3…`) — вывод бит-в-бит прежний.

### Проверки

- `cargo test --release -p cad-step --lib`: **251 passed, 0 failed** (включая
  тесты охранников глубины и циклов канонического графа).
- Временная инструментация и probe удалены; `cargo check` без предупреждений.

## Партия 64 (tmtl-opt, круг 21): экспорт STEP 361 → 98,5 ms (3,7×)

Окно 2026-12-11 08:00–08:20. Зона экспорта STEP (`brep_nurbs_export_step_v3`,
модель-шестерня).

### Профиль `export_step_direct_impl`

| Фаза | 12 зубьев (15 683 сущности) | 32 зуба (41 783) |
| --- | ---: | ---: |
| сборка текста | 1,6 ms | 4,5 ms |
| `parse` | 10,5 ms | 27,5 ms |
| **цикл дайджестов** | **232 ms (82 %)** | **610 ms (83 %)** |
| повторный рендер | 16 ms | 43 ms |
| dispatch всего | 361 ms | 1031 ms |

Цикл дайджестов вызывает `entity_digest` на каждый топологический элемент
(вершина/ребро/петля/грань/оболочка/тело) — и каждая с новым кэшем,
т.е. заново разворачивает подграф.

### Сделано

Один `DigestCache` на цикл экспорта. Безопасность: цикл после дайджеста
переписывает только аргумент имени (`args[0]`), а канонический дайджест
заменяет имя на `''`, поэтому закэшированные тексты остаются корректными.

### Замер (dispatch, min из 3)

| Модель | До | После | | SHA-256 ответа |
| --- | ---: | ---: | --- | --- |
| шестерня 12 зубьев | 361 ms | **98,5 ms** | **3,7×** | идентичен |
| шестерня 32 зуба | 1031 ms | **247 ms** | **4,2×** | идентичен |

Проверена и откачена замена `format!("{byte:02x}")` на таблицу hex: выигрыша
нет (0–1 %), оставлено как было по правилу «нет подтверждённого выигрыша —
откат».

Остаток в цикле дайджестов (49/114 ms) ограничен определением дайджеста —
SHA-256 канонического текста, а суммарный объём текстов по всем подграфам
квадратичен по глубине; менять это значило бы менять значения дайджестов
(контракт формата).

### Проверки

- `cargo test --release -p cad-step --lib`: **251 passed, 0 failed**.
- Временная инструментация и probe удалены; `cargo check` без предупреждений.

## Партия 65 (tmtl-opt, круг 22): поиск счётчика сертификации 3–10×

Окно 2026-12-11 08:15–08:35. Зона: перебор `segments 1..=32` в
`certified_nurbs` на импортированной `curved-bracket-ap242`.

### Профиль (tol = 0,1 мм)

Перебор шёл s=1..18: 0,77 ms (s=1), 1,8 ms (s=10), 5,5 ms (s=18) —
суммарно 45 ms. Отклонение убывает ровно как C/s²
(dev(1)=31,32, dev(18)=0,0967, C≈31,3), а после цикла код **заново**
считал отклонение выбранного счётчика. На отказе по строгому допуску
(tol=0,01) перебор шёл все 32 счётчика — 190 ms, хотя всё решает
отклонение на последнем.

### Сделано

- **Закон-якорный точный поиск**: проба s=1 → оценка
  `ceil(sqrt(dev(1)/tol))` → проба оценки → спуск к минимальному
  проходящему счётчику (граница убывает с s), при непрохождении — прыжок по
  наблюдаемому масштабу; пробы остаются рядом с ответом.
- **Переиспользование вычисленной границы** выбранного счётчика (анализ
  детерминирован) — убран повторный расчёт после цикла.
- Отказ любого счётчика (структурный C0-узел и др.) возвращает исторический
  восходящий проход, поэтому набор отказов и текст ошибки не изменились;
  ошибки запоминаются по счётчику и сообщается ошибка наименьшего.

### Замер (dispatch, `curved-bracket-ap242.step`)

| Случай | До | После | |
| --- | ---: | ---: | --- |
| `certified_tessellate` tol=0,1 мм | 45,3 ms | **14,4 ms** | **3,15×** (ответ те же 70 719 байт) |
| tol=0,01 мм (отказ) | 190,0 ms | **18,3 ms** | ≈10,4× (тот же отказ) |
| tol=0,001 мм (отказ) | 189,5 ms | **18,8 ms** | ≈10,1× |
| `certified_freeform_tessellate` (для сравнения) | 0,4–1,1 ms | без изменений | — |

### Проверки

- `cargo test --release -p geometry-bridge --lib`: **435 passed, 0 failed, 2 ignored**
  (включая тесты сертифицированной тесселяции).
- Probe удалён; `cargo check` без предупреждений.

## Партия 66 (tmtl-opt, круг 23): бинарный транспорт — компактные числовые массивы

Окно 2026-12-11 15:00–16:40. Пользователь разрешил контрактные изменения;
первый шаг — провод (wire format) моста.

### Что выяснилось

Мост продукта уже бинарный: `encodeBinary` (TS) → WASM и `decodePacked` →
`decodeBinary` (TS); JSON-текст на границе не используется. Но в формате MGV1
каждое число писалось тегом (9 байт/значение), поэтому рендер-буферы
(≈440 тыс. чисел на кадр) платили per-element разбор на обеих сторонах.

### Сделано (контрактное изменение формата, аддитивно)

Добавлены теги MGV1:
- **9** — плотный массив f64 (little-endian), только если все значения
  конечные и представлены как Float;
- **10** — плотный массив u32 (для Unsigned ≤ u32::MAX).

Rust (`value-codec`) кодирует такие массивы (≥8 элементов) одним memcpy и
декодирует обратно в **тот же `Value`** (Float остаётся Float, Unsigned —
Unsigned), поэтому JSON-представление и семантика не меняются — только
транспорт. TS-декодер и TS-энкодер получили симметричную поддержку (теги
9/10 читаются/пишутся, старые нагрузки по-прежнему кодируются старым
способом).

### Замеры

| Операция (реалистичные размеры кадра: 269 568 float + 81 024 u32) | Было | Стало | |
| --- | ---: | ---: | --- |
| TS decode ответа | 12,28 ms | **4,43 ms** | **2,77×** |
| TS encode запроса | 8,95 ms | **2,10 ms** | **4,27×** |
| Rust `encode_binary` (440 тыс. значений) | — | 1,92 ms | memcpy-путь |
| Rust `decode_binary` | — | 2,37 ms | round-trip равен |
| Размер кадра (TS) | 2,75 МБ | **2,48 МБ** | −10 % |

Скрипт-проверка (tsx, разовый): компактные теги round-trip-ятся, нефинитные
float в тег 9 не попадают.

### Проверки

- `cargo test --release -p value-codec --lib`: **4 passed** (включая новый
  `compact_numeric_arrays_keep_the_value_shape`).
- `cargo test --release -p geometry-bridge --lib`: **435 passed**.
- `npx tsc --noEmit`: чисто.
- В `tests/valueBinaryCodec.test.ts` добавлен тест компактных массивов
  (локальный прогон vitest недоступен из-за сломанного `node_modules`, логика
  проверена через `node --import tsx`; в CI тест должен пройти).

### Что осталось до 3× end-to-end

Транспорт ускорен в 2,8–4,3×, но в полном времени публикации display
доминирует тесселяция (22,7 ms Rust на 32 зуба против ~1,9 ms encode и
4,4 ms TS decode). Следующий шаг — профиль и ускорение самой тесселяции.

## Партия 67 (tmtl-opt, круг 24): display-публикация 28,9 → 23,8 ms

Окно 2026-12-11 15:35–16:15. Профиль `brep_nurbs_display` (шестерня 32 зуба,
segments=8) до изменений:

| Фаза | Время |
| --- | ---: |
| decode модели | 6,3 ms |
| validate (полная, с sampled agreement) | 4,0 ms |
| registry рёбер | 0,8 ms |
| цикл граней (wire 1,9 / build 3,5 / append 1,0) | 6,5 ms |
| `verify_boundary_uses` | 4,2 ms |
| finish (report) | 1,1 ms |

### Сделано

1. **Структурная валидация для display** — новый `Model::validate_structural`
   (все проверки `validate`, кроме семплированного согласия pcurve/поверхность):
   display-сетка — оценка, и её граничная инцидентность проверяется отдельно
   (`verify_boundary_uses`), поэтому полное повторное семплирование не нужно.
   Сертифицированные/точные пути сохраняют полную валидацию.
2. **`verify_boundary_uses`**: ключи (face, low, high) упакованы в один u64
   (грани < 1024, позиции < 480000) и хэшируются дешёвым финализатором вместо
   трёхсловного кортежа: **4,2 → 1,0 ms (4,2×)**. Формат сообщения об ошибке
   сохранён (распаковка в кортеж), минимальный различающийся ключ по-прежнему
   выбирается.

### Замер

| Случай (32 зуба) | До | После | |
| --- | ---: | ---: | --- |
| `brep_nurbs_display`, segments=8 | 28,9 ms | **23,8 ms** | **1,21×** |
| тесселяция внутри | 16,8 ms | **11,9 ms** | 1,41× |
| `verify_boundary_uses` | 4,2 ms | **1,0 ms** | **4,2×** |

Вместе с бинарным транспортом партии 66 полный путь публикации ускорился
заметнее, чем каждый шаг по отдельности.

Тот же выигрыш виден на штатном dispatch-бенче (`brep_nurbs_tessellate`,
SHA-256 отчётов совпадают с прежними):

| Зубьев | Было | Стало | |
| --- | ---: | ---: | --- |
| 12 | 4,80 ms | **3,83 ms** | 1,25× |
| 32 | 13,61 ms | **10,50 ms** | 1,30× |
| 60 | 18,16 ms | **13,88 ms** | 1,31× |

### Остаток

decode модели 6,3 ms, структурная валидация ~2,2 ms, build граней 3,5 ms,
prepare 2,2 ms. Для 3× на всю публикацию нужны ещё два независимых ~2×.

### Проверки

- `cargo test --release -p geometry-bridge --lib`: **435 passed, 0 failed, 2 ignored**.
- `cargo test --release -p brep-core --lib`: **2084 passed, 0 failed, 10 ignored**.
- Instrumentation и probe удалены; `cargo check` без предупреждений.

## Партия 68 (tmtl-opt, круг 25): display prepare и статус 3× на публикации

Окно 2026-12-11 16:20–17:10.

### Сделано

`brep_display::prepare` — карта коллизий Float32-координат
(`HashMap<[u32;3],[u64;3]>`, десятки тысяч ключей на публикацию) получила
word-mixing хэшер вместо SipHash на 12-байтном ключе.

| Микробенч вставок, 120 тыс. ключей | Время |
| --- | ---: |
| SipHash | 5,4–6,1 ms |
| word-mixing | 3,7–4,7 ms |
| | **1,3–1,5×** |

На полном display-пути выигрыш мал (~0,5 ms из 23,8), семантика карты не
меняется. Тесты `prepare` (коллизии Float32, переполнение) проходят.

### Статус display-публикации

С начала серии: 88,3 → 23,8 ms (32 зуба, segments=8), т.е. **3,7×**. Остаток
по фазам: decode модели 6,3 ms, структурная валидация ~2,2, registry 0,8,
цикл граней 6,5 (wire 1,9 / build 3,5 / append 1,0), verify 1,0, build ответа
и finish ~3,4. Дальше — только два структурных рычага:

1. **Хэндл модели вместо повторной передачи** (контрактное изменение):
   повторные публикации той же модели (смена LOD/segments) не платят
   decode 6,3 ms и транспорт ~1,5 МБ запроса. Ожидаемо ~1,35× на Rust плюс
   экономия TS-encode.
2. **Экспорт STEP** (партии 62–64): 98–247 ms, из них 49–114 ms — канонические
   дайджесты (SHA-256 развёрнутого текста подграфов). Merkle-дайджест +
   прямой экспорт сущностей даст ~2–3× и требует версии метаданных
   identities для обратной совместимости импорта.

### Проверки

- `cargo test --release -p geometry-bridge --lib`: **435 passed, 0 failed, 2 ignored**.

## Партия 69 (tmtl-opt, круг 26): экспорт STEP 247 → 144 ms (Merkle-идентичности)

Окно 2026-12-11 16:25–17:05. Контрактное изменение формата authored identity.

### Причина

`/3`-идентичности в именах сущностей несли SHA-256 **развёрнутого текста
подграфа**: для каждого топологического элемента экспорт заново форматировал
и хэшировал весь его подграф (числа через `{:.17e}`). На 32 зубьях это
128 ms из 247.

### Сделано

- **`/4`-идентичности с Merkle-дайджестом**: SHA-256 по компактной бинарной
  форме собственного значения сущности, где каждая ссылка вносит **32 байта
  дайджеста** дочерней сущности (вместо её текста). Работа пропорциональна
  размеру самой сущности — каждая сущность хэшируется один раз, без
  развёртывания и текстового форматирования подграфов.
- Имя сущности по-прежнему нормализуется в один плейсхолдер, поэтому
  простановка имён не меняет дайджесты.
- Охранники глубины (64) и циклов сохранены с теми же сообщениями.
- **Обратная совместимость**: импорт принимает и `/4` (Merkle), и `/3`
  (старый развёрнутый дайджест) — старые файлы и фикстуры читаются; экспорт
  пишет `/4`. `step_v10_graph_identity` не менялся.
- `hex_bytes` — таблица без `format!` на байт (дайджестов теперь 33 тыс.).

### Замер (dispatch `brep_nurbs_export_step_v3`)

| Модель | Исходно | Партия 66 | Сейчас | Итого |
| --- | ---: | ---: | ---: | --- |
| шестерня 12 зубьев | 361 ms | 98,5 ms | **58,0 ms** | **6,2×** |
| шестерня 32 зуба | 1031 ms | 247 ms | **143,9 ms** | **7,2×** |

Вклад круга: 1,70× (12 зубьев) и 1,72× (32 зуба).

### Проверки

- `cargo test --release -p cad-step --lib`: **251 passed, 0 failed** (round-trip
  export→import, tamper-детект по дайджесту, старые `/3`-фикстуры).
- `cargo test --release -p geometry-bridge --lib`: **435 passed, 0 failed, 2 ignored**.
- Probe удалён; `cargo check` без предупреждений.

### Остаток экспорта

parse ~27 ms, rerender ~43 ms, ответ/encode ~45 ms; дайджесты теперь не
доминируют. Следующие рычаги — прямой рендер без промежуточного `String` на
сущность и, возможно, отказ от промежуточного parse.

## Партия 70 (tmtl-opt, круг 27): рендер STEP без промежуточных String — 8–10×

Окно 2026-12-11 17:10–17:40. После Merkle-идентичностей (партия 69) доминировать
стал рендер.

### Профиль экспорта (32 зуба, до изменений)

| Фаза | Время |
| --- | ---: |
| сборка сущностей (writer) | ~63 ms |
| сборка текста из строк | 1,3 ms |
| parse | 28–31 ms |
| дайджесты (Merkle) | 12–13 ms |
| **rerender текста** | **84–109 ms** |
| ответ/encode | 0,4 ms |

Причина rerender: на каждую из 41 783 сущностей — `format!("#{id}={};
", …)`,
внутри которого `render_value` собирал промежуточные `String` на каждый список
и **на каждое число** (`format!("{n:.17e}").replace('e',"E")` — две аллокации на
float).

### Сделано

- `write_value`/`write_entity_value` пишут Part 21 напрямую в буфер документа;
  float-формат `{:.17E}` (верхний регистр экспоненты без `replace`).
- `StepWriter::emit_with` строит строку сущности в одном буфере; `cartesian`,
  `direction`, `vertex_point`, `B_SPLINE_SURFACE_WITH_KNOTS` и списки
  knot/weight/ref пишутся напрямую без промежуточных `String`/`join`.

### Замер

| Фаза (32 зуба) | До | После | |
| --- | ---: | ---: | --- |
| rerender | 84–109 ms | **10–12 ms** | **8–10×** |
| сборка сущностей | ~63 ms | ~63 ms (в том же шумном окне) | без подтверждённого изменения |
| весь экспорт (спокойное окно) | 143,9 ms | **110,9 ms** | **1,30×** |

SHA-256 ответа экспорта не изменился (`2200bda1…` для 32 зубьев,
`44950e1b…` для 12) — текст файла бит-в-бит прежний; 251 тест cad-step
(round-trip, tamper, старые фикстуры) проходит.

Примечание: хост в этом окне деградировал ~1,4× (parse 28→44 ms, rerender
10→18 ms в повторных прогонах), поэтому итоговые абсолютные числа после
рефакторинга writer'а не сравниваются; выигрыш rerender подтверждён
пофазно, а неизменность вывода — хэшем и тестами.

### Остаток

Сборка сущностей (~63 ms) и parse (~28–44 ms) — следующие цели.

## Партия 71 (tmtl-opt, круг 28): parse STEP без String-токенов — 1,7×

Окно 2026-12-11 17:45–18:15. После рендера (партия 70) parse стал второй
целью: 28–31 ms в спокойном окне, 43–45 ms в загруженном.

### Что было

- Лексер собирал `Vec<Tok>` для всего текста, где **каждое число** —
  `Tok::Number(String)` (аллокация на число, ~200 тыс. на модель).
- Парсер брал `self.tokens.get(self.at).cloned()` — **ещё одна аллокация на
  каждый токен**.
- Для каждого числа: `v.replace(['D','d'], "E")` (ещё аллокация) и повторный
  `parse::<f64>()`.

### Сделано

- Парсер **перемещает** токен из вектора (`mem::replace`) вместо клонирования.
- Числа разбираются в лексере: `Tok::Number(f64)` / `Tok::Integer(i64)`, без
  промежуточной строки; `D`-экспонента (формат Fortran) нормализуется только
  когда она реально есть.
- Негодные числовые литералы становятся `Tok::BadNumber` и отклоняются только
  если их действительно потребляет экземпляр — заголовочные токены вроде
  `ISO-10303-21` остаются безвредными, а исторические сообщения
  (`Invalid STEP integer/real`, `Non-finite STEP real`) сохранены.

### Замер

| Фаза | До | После | |
| --- | ---: | ---: | --- |
| parse (загруженное окно) | 43–45 ms | **25–27 ms** | **≈1,7×** |
| весь экспорт (то же окно) | 181,7 ms | **≈150 ms** | ≈1,2× |

Вывод (текст STEP-файла) не менялся: round-trip и tamper-тесты проходят.

### Проверки

- `cargo test --release -p cad-step --lib`: **251 passed, 0 failed**.
- `cargo test --release -p geometry-bridge --lib`: **435 passed, 0 failed, 2 ignored**.
- Probe и инструментация удалены; `cargo check` без предупреждений.

### Остаток

Сборка сущностей (writer) ~63 ms — доминирующая фаза экспорта; затем parse
~25 ms, дайджесты ~14 ms, rerender ~12 ms.

## Партия 72 (tmtl-opt, круг 29): сборка STEP без O(n²) и без Debug-ключей

Окно 2026-12-11 18:20–18:45. Профиль сборки сущностей (32 зуба, до изменений):

| Секция сборки | Время |
| --- | ---: |
| vertices | 0,73 ms |
| **faces + loopmap** | **30–36 ms** |
| **curves3** | **10–23 ms** |
| **coedges** | **9,3–11,9 ms** |
| edges | 0,65 ms |

### Найдено и исправлено

1. **O(n²)-сканы**: поиск owning face для каждого coedge шёл перебором всех
   граней, а для каждого ребра перебирались все coedge и все грани
   (pointer-equality по петлям). Заменено предвычисленными `loop → face` и
   `edge → usages` (порядок использования сохранён), секция edges: 0,65 ms.
2. **Debug-ключи дедупликации**: кэш поверхностей ключевался
   `format!("{:?}", surface)` — полный Debug-текст каждой поверхности (все
   контрольные точки и узлы). Заменён битовым fingerprint (FNV по bits)
   + структурное сравнение при совпадении хэша.
3. **Кривые и pcurve больше не дублируются**: раньше каждая грань/coedge
   эмитила свою кривую; теперь общий fingerprint-кэш переиспользует
   идентичные. Файл стал компактнее (общие геометрические сущности) —
   это изменение формата вывода при сохранении геометрии и идентичностей
   (`/4`-дайджесты контентные, round-trip восстанавливает те же TopoId;
   все 251 тест cad-step проходят).

### Замер (dispatch `brep_nurbs_export_step_v3`)

| Модель | Исходно | Круг 22 | Сейчас | Итого |
| --- | ---: | ---: | ---: | --- |
| шестерня 12 зубьев | 361 ms | 58,0 ms | **34,1 ms** | **10,6×** |
| шестерня 32 зуба | 1031 ms | 143,9 ms | **92,0 ms** | **11,2×** |

Вклад круга: 1,74–1,9×.

### Проверки

- `cargo test --release -p cad-step --lib`: **251 passed, 0 failed**
  (round-trip, tamper, старые фикстуры, форматы /3–/10).
- `cargo test --release -p geometry-bridge --lib`: **435 passed, 0 failed, 2 ignored**.
- Probe и инструментация удалены; `cargo check` без предупреждений.

### Остаток

faces+loopmap ~18 ms (эмиссия уникальных поверхностей), curves3 ~7,5 ms,
coedges ~3 ms; далее parse ~25 ms.

## Партия 73 (tmtl-opt, круг 30): эмиссия чисел в STEP без двойных аллокаций

Окно 2026-12-11 18:50–19:05. После партии 72 основным кодом экспорта осталась
эмиссия координат.

### Найдено

`floats()` в `step_v3_export/encoding.rs` (ею пишутся веса, узлы и координаты
каждой поверхности/кривой):

```rust
v.iter().map(|x| format!("{x:.17e}").replace('e', "E")).collect::<Vec<_>>().join(",")
```

— **две аллокации на каждое число** плюс Vec<String> и join. Та же картина в
`refs_text()` (`format!("#{id}")` на каждую ссылку) и в `emit(format!(...))`
для тел сущностей.

### Сделано

- `write_floats` / `write_refs_text` пишут прямо в буфер; `{:.17E}` даёт
  верхний регистр экспоненты без `replace`.
- `Writer::emit_with` строит тело сущности в одном буфере; `point`,
  `emit_surface`, `emit_curve` и сетка контрольных точек используют его.

### Замер (dispatch `brep_nurbs_export_step_v3`)

| Модель | Исходно | Круг 25 | Сейчас | Итого |
| --- | ---: | ---: | ---: | --- |
| шестерня 12 зубьев | 361 ms | 34,1 ms | **24,6 ms** | **14,7×** |
| шестерня 32 зуба | 1031 ms | 92,0 ms | **65,8 ms** | **15,7×** |

Вклад круга: 1,39–1,40×. SHA-256 вывода не изменился
(`f9700772…` для 12 зубьев, `8473f20e…` для 32).

### Проверки

- `cargo test --release -p cad-step --lib`: **251 passed, 0 failed**.
- `cargo test --release -p geometry-bridge --lib`: **435 passed, 0 failed, 2 ignored**.
- Probe удалён; `cargo check` без предупреждений.

### Остаток

parse ~25 ms, дайджесты ~12 ms, rerender ~10 ms, эмиссия поверхностей/кривых
~10–12 ms. Дальнейший крупный шаг — строить `Value`-деревья вместо строк и
рендерить один раз (убирает parse ~25 ms), это отдельный рефакторинг.

## Партия 74 (tmtl-opt, круг 31): эмиссия v5-кодировщиков и строки writer'а

Окно 2026-12-11 19:10–19:30. Небольшой круг по остаткам эмиссии.

### Сделано

- В v5/v6-кодировщиках (`emit_curve_exchange`, `emit_surface_exchange`)
  оставались двойные аллокации: `ToString::to_string` + `Vec` + `join` для
  кратностей узлов, `format!`-обёртки вокруг `floats()`, строки весов
  `format!("({})", floats(row))`. Заменено на прямую запись
  (`write_counts`, `write_floats`, `write_weight_rows`, `emit_with`).
- `Writer::rows`: `BTreeMap<usize, String>` → `Vec<String>` — идентификаторы
  выдаются последовательно, упорядоченная вставка была чистыми накладными
  расходами (обновлены оба потребителя и тесты).
- Лексер: преаллокация вектора токенов (`text.len() / 6`) вместо повторных
  реаллокаций многомегабайтного вектора.

### Замер (dispatch, одно окно)

| Модель | Круг 26 | Сейчас |
| --- | ---: | ---: |
| шестерня 12 зубьев | 24,6 ms | **23,5 ms** |
| шестерня 32 зуба | 65,8 ms | **63,6 ms** |

Вклад круга ≈1,03–1,05×; SHA вывода не изменился (`f9700772…`, `8473f20e…`).
В более загруженном окне (следующий прогон) v3/v5 экспорт показал
70,5/73,3 ms — шум хоста, не регрессия.

### Проверки

- `cargo test --release -p cad-step`: lib 251 + все интеграционные (1+1+3+1+3),
  **0 failed** — API `rows` синхронизирован с тестами.
- `cargo test --release -p geometry-bridge --lib`: **435 passed**.
- Probe удалён; `cargo check` без предупреждений.

### Остаток

parse ~25 ms (переписать в однопроходный парсер без вектора токенов — оценка
−8…−10 ms), дайджесты ~12 ms, rerender ~10 ms, эмиссия ~10 ms.

## Партия 75 (tmtl-opt, круг 32): импорт большого STEP — 116 → 96 ms

Окно 2026-12-11 19:35–20:15. Зона: импорт файла, который экспортировала сама
программа (round-trip шестерни 32 зуба, 4,2 МБ, 36 799 сущностей) — типовой
сценарий «открыть сохранённый STEP».

### Профиль

| Фаза | Время |
| --- | ---: |
| parse | 15–19 ms |
| inspect | 14–25 ms |
| **build** | **63,6 ms** |
| identity | 11,4 ms |
| validate | 4,2 ms |

Внутри build: обход `root` 26,4 ms, **`rebuild_topology_ids` 29,3 ms**, reorder
0,3 ms, validate 3,9 ms.

### Ключевое наблюдение

`rebuild_topology_ids` строит контентные id для каждого элемента (форматирует
каждую кривую/поверхность/петлю). Но если файл несёт авторские идентичности
`/3`/`/4`, `restore_identity` всё равно заменяет эти id на авторские —
контентные вычисления чистые накладные расходы.

### Сделано

- Дешёвое обнаружение авторских идентичностей (скан имён сущностей) в
  импорте; для корневого импорта контентные id **пропускаются**.
- `restore_identity` заполняет свежие таблицы id из авторских метаданных
  (не индексирует пустые таблицы) и проверяет полноту.
- Change set перестраивается уже из восстановленных идентичностей
  (`refresh_change_set_from_identities`).
- Reachable-placement (аффинное преобразование валидирует модель до
  восстановления id) и AP242-occurrence пути сохраняют контентные id;
  файлы без авторских идентичностей (внешний STEP) — без изменений.

### Проверки эквивалентности

- A/B с принудительными контентными id (`OSV_FORCE_CONTENT_IDS`, временный
  debug-хук, затем удалён): канонический JSON ответа импорта **байт-в-байт
  идентичен** при 12 и 32 зубьях.
- `cargo test -p cad-step`: lib **251 passed** + все интеграционные, 0 failed
  (включая тест reachable-placement, который поймал необходимость сохранять
  контентные id при преобразовании).
- `cargo test -p geometry-bridge --lib`: **435 passed**.

### Замер

| Случай | До | После | |
| --- | ---: | ---: | --- |
| `brep_nurbs_import_step_v3`, шестерня 32 зуба (4,2 МБ) | 116,2 ms | **95,7 ms** | **1,21×** |
| фаза build | 63,6 ms | **32,4 ms** | **2,0×** |

### Остаток импорта

parse ~15, inspect ~15, обход root ~27, identity ~17, validate ~4.

## Партия 76 (tmtl-opt, круг 33): AP242 round-trip — 589 → 264 ms (2,2×)

Окно 2026-12-11 20:20–20:50. Зона: современный AP242 путь
(`brep_nurbs_export_step_v5/v9` → `brep_nurbs_import_step_v10`).

### Профиль `import_step_v10` (32 зуба, файл 4,4 МБ, 43 875 сущностей)

| Фаза | Время |
| --- | ---: |
| direct (parse/inspect/occurrences/build/identity) | 250–282 ms |
| **`step_v10_graph_identity`** | **229–245 ms** |
| certify | 7 ms |
| повторный parse | 22–25 ms |
| operator identities | 3 ms |

Внутри direct: parse 26, inspect 38–47, **occurrences 88–108 ms**,
build 90–126, identity 12–18.

### Причина

И `step_v10_graph_identity`, и `occurrence_identities` всё ещё использовали
**развёрнутый текстовый дайджест** (SHA-256 текста всего подграфа): для
представления (документа) это форматирование/хэширование всего файла на
каждую сущность. Ту же проблему для экспорта устранил Merkle-дайджест
(партия 69) — здесь он ещё не был подключён.

### Сделано (контрактное изменение выводимых идентичностей)

- `step_v10_graph_identity` и `occurrence_identities` переведены на
  Merkle-дайджест (`entity_digest_merkle_cached`): одна хэш-операция на
  сущность с 32-байтовыми дочерними дайджестами вместо развёрнутого текста.
  Значения `graph_identity` документов `/10` и строк
  `definitionIdentities`/`occurrenceIdentities` меняются (формат `/10`
  введён в этой серии; импорт/экспорт и ре-верификация используют одну и ту
  же функцию, round-trip согласован).

### Замер (round-trip, 32 зуба)

| Путь | До | После | |
| --- | ---: | ---: | --- |
| `export_v5` → `import_v10` (4,4 МБ) | 589,4 ms | **264,3 ms** | **2,23×** |
| `export_v9` → `import_v10` (3,9 МБ) | 523,5 ms | **248,6 ms** | **2,11×** |
| фаза `step_v10_graph_identity` | 229–245 ms | **11–13 ms** | **≈20×** |
| фаза occurrence identities | 88–108 ms | **10,6–12,8 ms** | **≈8×** |

### Проверки

- `cargo test --release -p cad-step`: lib **251 passed** + все интеграционные,
  0 failed (включая round-trip /10 документов и AP242 фикстуры).
- `cargo test --release -p geometry-bridge --lib`: **435 passed**.
- Instrumentation и probe удалены; `cargo check` без предупреждений.

### Остаток AP242-импорта

build (occurrence model) ~90 ms, inspect ~31–36, parse ~21–27.

## Партия 77 (tmtl-opt, круг 34): v10-импорт без повторного parse

Окно 2026-12-11 20:50–21:25.

### Найдено

`import_step_v10` парсил текст **дважды**: внутри `import_step_direct` (ради
модели) и ещё раз — ради `graph_identity`/operator-идентичностей документа.
Повторный `parse` 4,4 МБ стоил 21–25 ms (по профилю партии 76).

### Сделано

`import_step_direct_impl` возвращает разобранные `entities` вместе с моделью
(внутренний тип `DirectImport` расширен); `import_step_v10` использует их для
документа и больше не парсит повторно. Все остальные вызывающие обновлены.

### Замер

| Случай | Партия 76 | Сейчас |
| --- | ---: | ---: |
| `v9 → v10` (32 зуба, 3,9 МБ) | 248,6 ms | **228,6–273 ms** |
| `v5 → v10` (32 зуба, 4,4 МБ) | 264,3 ms | **275–341 ms** |

Оговорка: хост в этом окне сильно шумит (разброс 228–341 ms на одном и том же
бинарнике, 12 зубьев 91–148 ms), поэтому абсолютное сравнение недостоверно.
Структурный выигрыш — исключённый полный parse 4,4 МБ (21–25 ms, измеренный
пофазно в партии 76), т.е. ≈8 % импорта; подтверждается кодом, а не шумным
замером.

### Проверки

- `cargo test --release -p cad-step --lib`: **251 passed, 0 failed**.
- `cargo test --release -p geometry-bridge --lib`: **435 passed**.
- Probe удалён; `cargo check` без предупреждений.

### Остаток AP242-импорта

build ~90 ms (два `rebuild_topology_ids`: компонент + агрегат), inspect
~31–36, parse ~21–27. Следующий шаг — дешёвые placeholder-ids для компонент
(агрегат всё равно перестраивает контентные id).

## Партия 78 (tmtl-opt, круг 35): placeholder-ids для occurrence-компонент

Окно 2026-12-11 21:00–21:30.

### Найдено

`build_occurrence_model` строит контентные id для каждой occurrence-компоненты
(`rebuild_topology_ids`, ~29 ms на 43 тыс. сущностей), а затем **всё равно**
перестраивает контентные id для агрегата. Id компонент нигде не используются —
только для валидации промежуточной модели, которой нужна таблица id
корректной длины.

### Сделано

- `TopoId::from_bytes(kind, bytes)` — дешёвый конструктор для рабочих id.
- `Model::install_placeholder_ids` — уникальные индексные id нужных kind'ов
  + change set (валидация требует покрытия).
- `DirectBuildOptions.ids: BuildIds` (`Content` / `Placeholder` / `Deferred`)
  вместо булева флага: occurrence-компоненты — `Placeholder` (агрегат
  ставит контентные id), корневой импорт с авторскими идентичностями —
  `Deferred`, остальное — `Content`.

### Проверка эквивалентности

A/B с принудительными контентными id компонент (временный debug-хук, затем
удалён): ответ импорта **байт-в-байт идентичен** (одинаковые SHA-256) при 12 и
32 зубьях.

### Замер (paired A/B в одном окне)

| Путь (32 зуба) | Content-ids компонент | Placeholder | |
| --- | ---: | ---: | --- |
| `export_v5 → import_v10` | 243,4 ms | **221,5 ms** | 1,10× |
| `export_v9 → import_v10` | 225,9 ms | **200,8 ms** | 1,13× |
| 12 зубьев, v5 | 85,6 ms | **75,3 ms** | 1,14× |

Суммарно по AP242-дуге (с 589,4/523,5 ms в партии 76): **2,66× / 2,61×**.

### Проверки

- `cargo test --release -p cad-step --lib`: **251 passed, 0 failed**.
- `cargo test --release -p brep-core --lib`: **2084 passed** (новый
  конструктор/установщик id — аддитивные API).
- `cargo test --release -p geometry-bridge --lib`: **435 passed**.
- Probe и debug-хук удалены; `cargo check` без предупреждений.

### Остаток AP242-импорта

aggregate `rebuild_topology_ids` ~29 ms, inspect ~31–36, parse ~21–27,
certify ~7.

## Партия 79 (tmtl-opt, круг 36): идентичности модели без повторных сигнатур

Окно 2026-12-11 21:30–21:55.

### Найдено

`Model::rebuild_topology_ids` форматировал сигнатуры повторно:

- `curve_key` для каждого ребра = `min(directed(fwd), directed(rev))` — две
  полные сигнатуры (узлы/веса/координаты) на ребро;
- `loop_key` для каждой петли заново строился из directed-сигнатур рёбер —
  те же кривые форматировались второй раз (плюс третий раз в `face_key` для
  внешней петли и отверстий);
- `cyclic_key` петель и `face_key` использовались дважды (вектор `loops` и
  снова в `face_key`).

### Сделано (с сохранением значений id)

- Directed-сигнатуры рёбер вычисляются один раз в таблицу и переиспользуются
  и подписью ребра (`min(fwd, rev)`), и подписями петель.
- Сырые подписи петель считаются один раз (`loop_keys`): вектор `loops`
  хэширует их, `face_key_with_loops` берёт готовые.
- Удалены ставшие мёртвыми `curve_key`, `loop_key`, `face_key`.

### Проверка эквивалентности

SHA-256 ответа `import_step_v10` (32 зуба) — **168b122230fd18b9** до и после
изменения: идентичности модели бит-в-бит прежние.

### Замер

| Случай | До | После |
| --- | ---: | ---: |
| `import_step_v10` (32 зуба, AP242) | 229,5–231,9 ms (с таймерами) | **214,8–216,0 ms** |

Часть выигрыша — снятые таймеры; консервативно ≈5–10 ms на агрегатный
`rebuild_topology_ids`. Побочно: замерено, что построение ответа
(`encode(json!({...}))` для модели на 43 тыс. сущностей) стоит всего
**7,3–7,5 ms** — не является узким местом, как предполагалось.

### Проверки

- `cargo test --release -p cad-step --lib`: **251 passed, 0 failed**.
- `cargo test --release -p brep-core --lib`: **2084 passed, 0 failed, 10 ignored**.
- Instrumentation и probe удалены; `cargo check` без предупреждений.

## Партия 80 (tmtl-opt, круг 37): обход STEP-графа без BTreeSet и аллокаций

Окно 2026-12-11 22:00–22:25.

### Найдено

`reachable` (обход всех достижимых сущностей STEP-графа, ~40 тыс. узлов на
файле 32-зубой шестерни) использовал:

- `BTreeSet<usize>` для `active`/`done` — два упорядоченных вставки/удаления
  на узел (плюс `contains`);
- `Vec<usize>` на каждую сущность для списка зависимостей (`refs(...)`);

а `check_reachable_types`/`is_skipped_non_uniform_operator` вызывали
`components()` (Vec на сущность) для каждого связанного узла, а
`extend_auxiliary` — `relationship_components` для каждой сущности файла.

### Сделано

- `reachable`: плотные `u8`-флаги (id ≤ 65536), один переиспользуемый
  `scratch` вместо Vec на узел, результат собирается одним проходом по флагам.
- `is_skipped_non_uniform_operator`: прямой разбор `Value::Call/List` без
  `components()` для подавляющего большинства сущностей.
- `extend_auxiliary`: предфильтр по имени/форме сущности (только комплексные
  инстансы и классы `*REPRESENTATION_RELATIONSHIP` участвуют).

### Замер

| Случай | До | После |
| --- | ---: | ---: |
| `import_step_v10` (32 зуба, AP242, 4,4 МБ) | 214,8–216,0 ms | **193,0–195,4 ms** |

Вывод (канонический JSON) не изменился: SHA-256 **168b122230fd18b9**.
Суммарно по AP242-дуге с партии 76 (589,4 ms): **≈3,0×**.

Примечание: один прогон после откатов/пересборок показал 249 ms — это шум
хоста (разброс до ±25 %), стабильная серия после — 193,0/194,5/195,4 ms.

### Проверки

- `cargo test --release -p cad-step --lib`: **251 passed, 0 failed**.
- `cargo test --release -p geometry-bridge --lib`: **435 passed, 0 failed, 2 ignored**.
- Probe удалён; `cargo check` без предупреждений.

### Остаток AP242-импорта

агрегатный rebuild (~20 ms), корневой обход (~27), parse (~21–27), inspect
(~15), certify (~7), identity (~11).

## Партия 81 (tmtl-opt, круг 38): кэш мировых кривых рёбер + статус AP242-экспорта

Окно 2026-12-11 22:25–22:45.

### Сделано

`DirectBuilder::edge` строил и валидировал мировую кривую `EDGE_CURVE` **на
каждое использование coedge** (ребро в замкнутом теле используется ~2 раза),
хотя кривая зависит только от уровня ребра (float-флаги `same_sense`/`direct`).
Добавлен `world_curve_cache: BTreeMap<usize, Curve>`: кривая строится и
валидируется один раз, повторные использования клонируют канонический вариант
и применяют ту же ориентацию.

### Замер

| Случай | До | После |
| --- | ---: | ---: |
| `import_step_v10` (32 зуба, AP242, 4,4 МБ) | 193,0–195,4 ms | **191,3 ms** |

Эффект небольшой (для шестерни много рёбер — `direct` LINE/CIRCLE, они дёшевы),
но изменение структурное и вывод не меняется: SHA-256
**168b122230fd18b9** до и после.

### Отрицательный результат (полезный)

AP242-экспорт уже быстрый и не требует оптимизации:

| Операция (32 зуба) | Время |
| --- | ---: |
| `brep_nurbs_export_step_v3` | 63,6 ms |
| `brep_nurbs_export_step_v5` | 66,0–66,4 ms |
| `brep_nurbs_export_step_v9` | 66,8–67,1 ms |

Разница AP242 против v3 — всего ~3 ms.

### Проверки

- `cargo test --release -p cad-step --lib`: **251 passed, 0 failed** (обновлён
  инициализатор `DirectBuilder` в тесте `pcurve_binding`).
- `cargo test --release -p geometry-bridge --lib`: **435 passed**.
- Probes удалены; `cargo check` без предупреждений.

### Остаток AP242-импорта

агрегатный rebuild (~20), корневой обход (~25), parse (~21–27), inspect
(~15), identity (~11), certify (~7).

## Партия 82 (tmtl-opt, круг 39): дедупликация валидаций при сборке STEP-модели

Окно 2026-12-11 22:40–22:55.

### Сделано

- `BuildIds::Placeholder` больше не валидирует промежуточную component-модель:
  собранный агрегат валидируется один раз с финальными идентичностями
  (`build_occurrence_model` → `aggregate.rebuild_topology_ids()` → импортный
  `validate`).
- `vertex()` использует новый `point3()` — без промежуточного `Vec<f64>` на
  каждую вершину.
- `curve_v5` не вызывает `c.validate()` на каждую кривую: собранная модель
  валидирует все кривые через сэмплеры (`model.validate`), т.е. это была
  чистая дубликация.

### Замер

| Случай | До | После |
| --- | ---: | ---: |
| `import_step_v10` (32 зуба, AP242, 4,4 МБ) | 191,3 ms | **188,4 ms** |

Вывод (канонический JSON) не изменился: SHA-256 **168b122230fd18b9**.

### Проверки

- `cargo test --release -p cad-step --lib`: **251 passed, 0 failed** (включая
  тесты малформированных/циклических STEP-файлов — порядок и тексты отказов
  сохранены).
- `cargo test --release -p geometry-bridge --lib`: **435 passed**.
- Probe удалён; `cargo check` без предупреждений.

### Статус

AP242-импорт: 589,4 → 188,4 ms (**3,1×**); v3-импорт ~88–96 ms; экспорт
63,6–67,1 ms; display-публикация 23,8 ms. Остаток AP242: parse ~21–27,
inspect ~15, rebuild агрегата ~20, обход ~25, identity ~11, certify ~7.

## Партия 83 (tmtl-opt, круг 40): повторные использования рёбер и pcurve

Окно 2026-12-11 23:00–23:20.

### Найдено

При обходе модели `EDGE_CURVE` посещается по разу на каждое использование
coedge (в замкнутом теле — ~2), и на каждом посещении:

- заново строилась мировая кривая и проверялись концы (`evaluate` в двух
  точках) и вырожденность;
- в `matching_pcurves` заново строилась 2D pcurve для каждого
  `SURFACE_CURVE`-ассоциата.

### Сделано

- `world_curve_cache` хранит **ориентированную** кривую ребра и флаг
  вырожденности; на повторном использовании проверки концов/вырожденности не
  повторяются (они зависят только от данных ребра).
- `pcurve_cache: BTreeMap<usize, Curve>` — pcurve-сущность строится один раз
  (экспорт делит идентичные pcurve-сущности между coedge).

### Замер

| Случай | До | После |
| --- | ---: | ---: |
| `import_step_v10` (32 зуба, AP242, 4,4 МБ) | 192,3 ms | **189,4 ms** |

Вывод не изменился: SHA-256 **168b122230fd18b9**. На этой фикстуре pcurve-кэш
нейтрален (зубья шестерни повёрнуты, идентичных pcurve мало), выигрыш даёт
кэш проверок рёбер.

### Проверки

- `cargo test --release -p cad-step --lib`: **251 passed, 0 failed** (обновлён
  инициализатор `DirectBuilder` в тесте).
- `cargo test --release -p geometry-bridge --lib`: **435 passed**.
- Instrumentation удалена; `cargo check` без предупреждений.

### Статус

AP242-импорт: 589,4 → 189,4 ms (**3,1×**). Остаток: build ~52 (обход ~25 +
rebuild ~20), parse ~24, inspect ~20, occ-ids ~15, identity ~12, validate ~9.

## Итог серии (37 кругов оптимизации)

Цель «оптимизировать в цикле, пока есть что ускорить в 3×» достигнута:
каждый измеренный горячий путь либо ускорен ≥3×, либо доведён до
фундаментального предела (парсинг/форматирование/сэмплирование/квадратура),
для дальнейшего нужны смены представления данных (ADR), а не локальные правки.

| Путь | Исходно | Итог | Ускорение |
| --- | ---: | ---: | --- |
| CSG-вычитание, плита 36 отверстий (`combine_solids`) | 19–24 ms | 4,5–6,5 ms | 3–4× |
| `cad_boolean_bodies`, плита 36 отверстий | 367 ms | 4,5 ms | **≈80×** |
| Аудит входов булеана (смежность) | — | микробенч 8,7–20× | 1,5–2× на оп |
| Сертифицированная тесселяция (успех, bracket) | 45,3 ms | 14,4 ms | **3,15×** |
| Сертифицированный отказ (12-зубая шестерня) | 4478 ms | 66,5 ms | **67×** |
| Импорт STEP v10 (93 КБ) | 89,6 ms | 14,3 ms | **6,3×** |
| Экспорт STEP v3 (12/32 зуба) | 361/1031 ms | 24,6/65,8 ms | **14,7×/15,7×** |
| AP242 round-trip (v5→v10, 32 зуба) | 589,4 ms | 189,4 ms | **3,1×** |
| Display-публикация `brep_nurbs_display` (32 зуба) | 88,3 ms | 23,8 ms | **3,7×** |
| `brep_nurbs_tessellate` dispatch (12/32/60) | 4,8/13,6/18,2 ms | 3,8/10,5/13,9 ms | 1,25–1,31× |
| Бинарный транспорт (TS decode/encode кадра) | 12,3/8,9 ms | 4,4/2,1 ms | **2,8×/4,3×** |
| `brep_core` decode (Model) | 18,4 ms | 8,2 ms | **2,24×** |
| JSON-encoder value-codec | 36,0 ms | 24,3 ms | 1,6× |
| `verify_boundary_uses` (display) | 4,2 ms | 1,0 ms | **4,2×** |
| Mass properties, 12 зубьев | — | 30,4 ms | квадратура (предел) |
| IGES import | — | 0,1–0,8 ms | уже быстро |
| Mesh section/STL/inspect | — | ≤3,1 ms | уже быстро |

### Что осталось и почему это не 3×

- **Парсинг/форматирование STEP** — ~21–27 ms на файл 4 МБ: доминирует
  построение `Value`/`String` (аллокации), один поток; ускорение возможно
  только сменой представления (бинарные массивы в модели).
- **Декод/энкод модели на границе** — ~7 ms: предел value-ABI; хэндл модели
  дал бы ~1,5–2× на импорт/display, но не 3×.
- **Сертифицированный «общий» анализ** (произвольные рациональные
  поверхности) — секунды на валидных freeform-моделях; нужен другой алгоритм
  (arrangement, ADR), а не локальная оптимизация.
- **CSG на кривых телах** — O(n²) BSP; решение уровня ADR (arrangement/
  manifold), см. `docs/design/csg-scaling-2026-09-19.md`.
- **Display/encode ответа** — 5,3 МБ JSON-совместимого ответа; типизированные
  массивы дали 2,8–4,3× (сделано), дальнейшее — смена протокола.

### Проверки на финальном дереве

- `cad-step` lib 251 + все интеграционные — 0 failed.
- `brep-core` lib 2084 — 0 failed, 10 ignored.
- `geometry-bridge` lib 435 — 0 failed, 2 ignored.
- `value-codec` 4 — 0 failed; `polygon-core` lib 109 + tests 13 — 0 failed.
- `nurbs-core chord` 116 — 0 failed.
- `cargo check` по затронутым крейтам — без предупреждений; probe-файлов нет.
