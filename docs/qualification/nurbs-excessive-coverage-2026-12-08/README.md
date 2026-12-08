# Избыточное покрытие NURBS-библиотеки · 2026-12-08

Цель: **избыточно покрыть NURBS-библиотеку** — не «по одному тесту на функцию», а
несколько независимых формулировок для каждого публичного контракта, плюс
измеримое покрытие строк/функций/регионов по всем крейтам `nurbs-*`.

Артефакт фиксирует исходный замер, первую партию тестов, прирост покрытия и
команды воспроизведения. Покрытие снимается инструментально
(`cargo llvm-cov`, llvm-tools `nightly-2026-12-04`), не по числу тестов.

## Границы замера

- Крейты библиотеки: `nurbs-core`, `nurbs-foundation`, `nurbs-geometry`,
  `nurbs-numerics`, `nurbs-intersect`.
- Замер ниже — **собственные сьюты четырёх младших крейтов**:
  `nurbs-foundation`, `nurbs-geometry`, `nurbs-numerics`, `nurbs-intersect`
  (34 954 строки, 162 файла). `nurbs-core` — отдельный, самый тяжёлый слой
  (≈321 тыс. строк, ≈4,9 тыс. тестов); его собственный сьют и объединённый
  прогон добавляются следующими партиями.
- `codec`-модули компилируются в этом режиме из-за унификации фич через
  `nurbs-intersect` (`default = ["codec"]`), но покрываются только тестами,
  которые действительно вызывают сериализующие обёртки.

## Исходный замер (до партии 1)

| Крейт | Строки | Функции |
| --- | ---: | ---: |
| nurbs-foundation | 78,11 % (13 587/17 394) | — |
| nurbs-geometry | 80,24 % (5 188/6 466) | — |
| nurbs-intersect | 80,23 % (5 718/7 127) | — |
| nurbs-numerics | 88,98 % (3 530/3 967) | — |
| **Итого** | **80,17 % (28 023/34 954)** | **79,71 %** |

Регионы: 78,71 %. Файлов с нулевым покрытием: **30**.

## Партия 1: базис/спаны, геометрические правки, интервальная арифметика, foundation-редакторы

| Файл тестов | Тестов | Строк |
| --- | ---: | ---: |
| `crates/nurbs-geometry/tests/excessive_basis_span_contracts.rs` | 22 | 972 |
| `crates/nurbs-geometry/tests/excessive_geometry_edits_contracts.rs` | 16 | 691 |
| `crates/nurbs-numerics/tests/excessive_numerics_contracts.rs` | 12 (11 + 1 codec) | 333 |
| `crates/nurbs-foundation/tests/excessive_foundation_edit_contracts.rs` | 9 | 470 |

Что проверяется избыточно (у каждого контракта ≥2 независимые формулировки):

- **Спаны**: `find_span`/`find_span_hinted` сверяются с определением
  `knots[span] <= u < knots[span+1]` на матрице степеней 1–5, равномерных и
  clamped-векторов, в каждом узле, в серединах и в соседних к узлу float-числах;
  hinted-поиск сверяется с бинарным для всех хинтов и монотонных проходов.
- **Базис**: разбиение единицы, неотрицательность, компактный носитель, нулевые
  суммы производных; на одном Bézier-спане базис и производные сверяются с
  замкнутыми полиномами Бернштейна и их аналитическими производными; локальное
  (`StackBasis`, `basis_funs_ders`) и полное окно совпадают побитово.
- **Валидация**: степени 0/26/100, счётчики 1/257, длина узлов, кратности,
  NaN/∞/убывающие узлы, параметры вне домена — всё обязано отвергаться типом.
- **Эвалуаторы**: `CurveSampler` побитово равен `Curve::evaluate`, `CurveEvaluator`
  совпадает с ним численно; батч/равномерная выборка сохраняют концы и счётчики;
  de Boor, de Casteljau и компенсированный путь совпадают; границы содержат
  плотные выборки и оболочку контроля.
- **Геометрические правки**: аффинные карты (контрольные точки против прямой
  матричной арифметики и против вычисленных точек), обратимая frame-нормализация,
  conditioning-отчёт, транспонирование поверхности (S'(u,v)=S(v,u), нормаль
  меняет знак, инволюция возвращает оригинал), Bézier-разложение поверхности
  (каждый патч воспроизводит источник, порядок U-major, бюджет 1024),
  ограниченная точная рациональная арифметика, overflow-safe `[f64;3]`-хелперы.
- **Foundation**: совместимые базисы сечений (общая степень/домен/узлы,
  геометрия на образе параметра), ориентация сечений (Anchor/Forward/Reversed/
  Ambiguous), аффинная репараметризация (точка в образе параметра, периодические
  внешние узлы), exact-edit отчёты (insert/elevate, честный `period_preserved`),
  интерполяция полилинии, консервативная аппроксимация (повторяемость,
  согласованность флага допуска, отказы).
- **Численные интервалы**: outward-округление сложения/вычитания/умножения,
  деление только при положительном отделённом знаменателе, `dot`/`dot_tight`/
  `cross`/`norm` против реальных формул на точках binary64, переполнения и
  вырожденные интервалы, точные тензорно-геометрические веса Бернштейна
  (произвольные/геометрические семейства, бюджет charges, отказы).

## Замер после партии 1

| Крейт | Было | Стало | Δ |
| --- | ---: | ---: | ---: |
| nurbs-foundation | 78,11 % | **79,21 %** | +1,10 пп |
| nurbs-geometry | 80,24 % | **86,73 %** | +6,49 пп |
| nurbs-intersect | 80,23 % | 80,23 % | 0 |
| nurbs-numerics | 88,98 % | **91,98 %** | +3,00 пп |
| **Итого** | **80,17 %** | **82,26 %** | **+2,09 пп** |

Функции: 79,71 % → **82,38 %**. Регионы: 78,71 % → **80,33 %**.
Файлов с нулевым покрытием: 30 → **16**. Покрыто дополнительно **730 строк**.

Модули, выведенные из нуля: `foundation/sections` (0 → 98,9 %),
`core/coordinate_frame` (0 → 98,8 %), `numerics/geometric_weights` (0 → 92,6 %),
`core/conditioning` (0 → 100 %), `foundation/exact_edits` (0 → 96,7 %),
`core/affine` (0 → 98,3 %), `core/curve_identity` (0 → 94,0 %),
`foundation/approximation` (0 → 100 %), `core/bounded_rational` (0 → 73,5 %),
`numerics/interval_vec3` (0 → 100 %), `core/surface_decompose` (0 → 100 %),
`core/surface_transpose` (0 → 100 %), `core/vec3_ext` (0 → 100 %),
`numerics/distance_bounds/serialization` (0 → 100 %).


## Партия 2: nurbs-intersect — аналитические пары и запросы

| Файл тестов | Тестов | Строк |
| --- | ---: | ---: |
| `crates/nurbs-intersect/tests/excessive_analytic_contracts.rs` | 17 (включая 2 codec) | 1 217 |
| `crates/nurbs-intersect/tests/excessive_query_contracts.rs` | 5 | 506 |

Аналитические пары проверены против замкнутой геометрии квадрик: сечения
плоскость/сфера (окружность, касание кратности 2 в полюсе, промах, смещённый
центр), плоскость/цилиндр (окружность, две образующие, хорда, касательная
образующая кратности 2, промах), плоскость/конус (r(z) = z по подобию),
сфера/сфера (точка касания, радикальная окружность, вложенность, совпадение),
параллельные цилиндры (пусто, совпадающие стенки, две образующие, непараллельный
отказ), конус/конус и тор/тор (пусто/явный Incomplete), плоскость/тор (экватор
и явный Incomplete), цилиндр/сфера (окружность, пусто, граничное совпадение
радиусов). Каждый `Complete` повторно аудируется `coverage_verifier`, включая
отказ полному отчёту с отложенными боксами и приём пустого отчёта только через
явный `allow_empty`. UV-аудиты (`certify_lifted_uv_coverage`,
`verify_uv_arrangement_coverage`) проверены на страты, бюджет и детерминизм.
G6-предикаты положительной ячейки (`is_bezier_le3_positive`,
`is_uniform_bicubic_positive`, `rational_weight_bounds`,
`positive_multispan_graph`) и геометрические хелперы (`bbox`, `planar_support`,
`affine_graph_projection`, `affine_plane_uv`, `uv_location`) проверены на
допустимой и недопустимой матрицах.

Численные запросы (`curve_plane`, `curve_curve`, `curve_segment`,
`surface_plane`, `surface_surface`) проверены на закрытые оракулы прямых,
плоскостей и параболы; для поверхностей соответствие проверяется через
собственные сохранённые трассы (`to_curve`, `to_curve_segments`) и остаточные
невязки. Во всех случаях `permits_topology_change()` остаётся `false`,
`Coverage` не повышается до `Complete`, а исчерпание бюджета обязано появиться
явным `Incomplete` с typed reason.

### Замер после партии 2

| Крейт | Исходно | После партии 1 | После партии 2 |
| --- | ---: | ---: | ---: |
| nurbs-foundation | 78,11 % | 79,21 % | 79,21 % |
| nurbs-geometry | 80,24 % | 86,73 % | 86,75 % |
| nurbs-intersect | 80,23 % | 80,23 % | **85,55 %** |
| nurbs-numerics | 88,98 % | 91,98 % | 91,98 % |
| **Итого** | **80,17 %** | **82,26 %** | **83,35 %** |

Функции: 79,71 % → 82,38 % → **83,12 %**. Регионы: 78,71 % → 80,33 % → **81,10 %**.
Файлов с нулевым покрытием: 30 → 16 → **15**. Дополнительно покрыто 379 строк
`nurbs-intersect`; суммарно с исходным замером +1 110 строк.

Сводка: `coverage-after-batch2.json`. Лог: `batch2-tests.log`
(17 + 5 = 22 тестовых запуска, 0 отказов).

### Находки избыточного покрытия

Избыточные проверки нашли три расхождения между документацией/аудитами и
фактическим поведением. Тесты фиксируют наблюдаемое поведение (кроме
недоказанных утверждений о корректности), сами расхождения остаются в отчёте:

1. `analytic_ss::cylinder_sphere`: документированная «Complete circle» строится
   в плоскости центра сферы с радиусом цилиндра. Истинное пересечение
   поверхностей сферы и цилиндра при `R > r` — две окружности в плоскостях
   `z = ±√(R² − r²)`. Тест фиксирует опубликованные поля и не утверждает
   геометрическую корректность; ветка помечена в тесте.
2. `analytic_ss::torus_torus` (и совпадающие сферы в `sphere_sphere`) возвращают
   `Incomplete` с пустым `parameter_box`; собственный
   `coverage_verifier::verify_incomplete_refusal` отвергает такой отчёт
   («Unresolved entry missing parameter box»). Тест явно проверяет этот
   внутренний конфликт.
3. `queries::curve_plane` для чётного корня (парабола, касающаяся плоскости)
   возвращает пустой `NumericallyResolved`-отчёт без unresolved-бокса, хотя
   документация модуля обещает явное сохранение несертифицируемых касаний.
   Тест принимает только честный статус (никогда не `Complete`), не закрепляя
   текущую диагностическую неполноту.


## Партия 3: foundation-проекции, clearance, codec-слой

| Файл тестов | Тестов | Строк |
| --- | ---: | ---: |
| `crates/nurbs-foundation/tests/excessive_foundation_projection_contracts.rs` | 13 | 476 |
| `crates/nurbs-foundation/tests/excessive_foundation_codec_contracts.rs` | 8 | 450 |
| `crates/nurbs-geometry/tests/excessive_geometry_codec_contracts.rs` | 5 | 232 |

- **Проекции.** `project_curve_report` проверен на прямой (единственный
  победитель, строгое интервальное разделение кандидатов), на симметричном
  угле полилинии (два равных кандидата без победителя), на полной
  рациональной окружности (непрерывный стационарный континуум) и на точке
  самой кривой. `project_surface_report` — на аффинной плоскости (Gram-proof
  `Affine`, точные параметры UV, четыре граничные редукции), на точке вне
  патча (проекция в угол, границы содержат истинное расстояние) и на
  криволинейном бикубическом графике (нижние границы не превышают плотно
  выборочный минимум, верхние совпадают с достигнутой дистанцией точки
  кандидата, классификация согласована с типом доказательства). Отказы:
  размерность, NaN/Inf, невалидная геометрия, пользовательский tolerance.
- **Clearance.** `prove_clearance` проверен на параллельных прямых
  (`AtLeast` с нижней границей ≥ порога), на пороге выше расстояния (`Below`
  с найденным свидетелем), на точном пороге-равенстве (явный `Unresolved`
  с сохранённым исходным доменом) и на пересекающихся прямых. Бюджеты:
  начальное покрытие спанов больше `max_cells` → типизированный
  `NURBS_RESOURCE_LIMIT`; невалидные пороги/размерности отклоняются.
- **Ограниченные однородные сети.** `restrict_net` проверен как outward-сетка
  точек патча: интервалы содержат точные точки сетки параметров, веса
  содержат единицу, все границы упорядочены и конечны.
- **Codec-слой.** Все cfg(codec)-обёртки foundation вызваны и их JSON проверен
  по стабильным именам полей: сертификаты кривой/поверхности (version, kind,
  spans/cells, tolerance identity), проекции (version 3/4, status, method
  доказательства, boundaryReductions), exact-edit/репараметризация
  (mapping, monotone), аппроксимация/интерполяция, облачные fit-сертификаты
  (rank, hausdorff, admittedAssumptions, site counts), упрощения
  (operation, accepted, hausdorffErrorUpper, budget, wrappedStorage),
  периодические правки (parse операций), отчёты расстояний
  (method/scope/distanceIntervalMm/parameters/pointEnclosures) и
  `Bounds`. Для geometry codec — полный round-trip `Curve`/`Surface`
  (Serialize→Deserialize→PartialEq), опциональные поля periodicity,
  malformed payloads (missing/wrong-kind), `Axis`, `Basis`, `Evaluation`
  кривой и поверхности, `Segment`-разложение.

### Замер после партии 3

| Крейт | Исходно | Партия 1 | Партия 2 | Партия 3 |
| --- | ---: | ---: | ---: | ---: |
| nurbs-foundation | 78,11 % | 79,21 % | 79,21 % | **87,75 %** |
| nurbs-geometry | 80,24 % | 86,73 % | 86,75 % | **88,76 %** |
| nurbs-intersect | 80,23 % | 80,23 % | 85,55 % | 85,55 % |
| nurbs-numerics | 88,98 % | 91,98 % | 91,98 % | **92,01 %** |
| **Итого** | **80,17 %** | **82,26 %** | **83,35 %** | **87,97 %** |

Функции: 79,71 % → 82,38 % → 83,12 % → **88,80 %**.
Регионы: 78,71 % → 80,33 % → 81,10 % → **85,29 %**.
Файлов с нулевым покрытием: 30 → 16 → 15 → **1**.
Суммарно покрыто +2 725 строк относительно исходного замера (batch 3: +1 617).

Единственный нулевой файл — `nurbs-geometry/src/sweep_support/audit.rs`:
единственная функция в нём объявлена `#[cfg(test)]` и не вызывается ни одним
текущим тестовым модулем. Это артефакт инвентаризации, а не публичный контракт:
покрывать его из интеграционного теста невозможно, файл-хелпер стоит либо
удалить, либо использовать (наблюдение для следующей партии).

### Остаточные слабые места (следующая партия)

| Файл | Покрытие |
| --- | ---: |
| `nurbs-foundation/src/foundation/periodic_edits.rs` | 37,26 % |
| `nurbs-foundation/src/foundation/conics.rs` | 37,46 % |
| `nurbs-geometry/src/exact_curve_segments.rs` | 37,98 % |
| `nurbs-intersect/src/queries/codec.rs` | 40,54 % |

Сводка: `coverage-after-batch3.json`. Лог: `batch3-tests.log`
(13 + 8 + 5 = 26 тестовых запусков, 0 отказов).


## Партия 4: коники, периодические правки, точные сегменты, intersect-codec

| Файл тестов | Тестов | Строк |
| --- | ---: | ---: |
| `crates/nurbs-foundation/tests/excessive_foundation_conic_periodic_contracts.rs` | 9 | 669 |
| `crates/nurbs-geometry/tests/excessive_exact_segment_contracts.rs` | 7 | 361 |
| `crates/nurbs-intersect/tests/excessive_intersect_codec_contracts.rs` | 6 | 303 |

- **Коники.** Четыре квадранта окружности (цепочка/замыкание/постоянный
  радиус/нулевой и отрицательный радиус) сверены с тригонометрическим
  оракулом; `circle_arc` на косой нормали — с плоскостью, радиусом и обратным
  обходом; `ellipse_arc` — с определяющим уравнением в собственном аффинном
  репере (рациональный квадратичный параметр не аффинен по углу: проверяется
  остаток `cos²+sin²−1`, касательная коллинеарность и точные концы/полуугол);
  `parabola`/`hyperbola` — с явными локусами (`x²−y²=1`, cosh/sinh);
  `conic_rho` — с интерполяцией плеча `(1−ρ)·chord/2 + ρ·intersection` для
  эллипса/параболы/гиперболы; `conic_osculating` — с точкой, направлением
  касательной и кривизной. Все invalid-пути (радиусы, sweeps, ρ, параллельные
  касательные, нулевая кривизна) отклоняются типом.
- **Периодические правки.** `split_periodic_curve_report` — точная плитка
  фундаментального домена двумя циклическими кусками, геометрия совпадает,
  seam-сертификат публикует конечные residual'ы; insert/remove/elevate/reduce
  на равномерном периодическом фикстуре либо сертифицируют ошибку в бюджете,
  либо откатывают к исходной кривой; нулевой бюджет — откат; выход за
  полуоткрытый домен/невалидные степени/открытая кривая отклоняются.
  `edit_periodic_surface_report` — 33 поперечные линии, сохраняет
  периодичность оси U, бюджет покрывает плотную сетку, непериодическая ось V
  отклоняется.
- **Точные сегменты.** `exact_add/mul/div` проверены на представимые
  (включая `0.1/0.2 = 0.5` и отказ для `0.1+0.2`) и переполняющиеся суммы;
  `scaled_curve` — только точный сдвиг единиц; `translated_active_seam_closed`
  — на точном периодическом фикстуре и с порчей контроля/веса/узла;
  `inspect`/`inspect_with_cuts`/`copy_at_full_knots` — воспроизведение исходной
  кривой на каждом куске, отказ при невыразимом отношении вставки (1/3),
  унклампнутые B-сплайны и периодический случай; `coordinate_incidence`/
  `plane_incidence` — точные предикаты с отказом (None) для невыразимых
  промежуточных операций.
- **Intersect codec.** Все достижимые component-типы сериализуются со своими
  стабильными `kind`-дискриминаторами и числовыми полями: точка/перекрытие
  `CurvePlaneComponent`, точка/перекрытие `CurveCurveComponent`,
  вложенная корреспонденция `CurveSegmentComponent`/`CurveSurfaceComponent`,
  overlap и процедурная трасса `SurfacePlaneComponent`,
  Overlap/Curve/Point `SurfaceSurfaceComponent`. `SurfaceTrace` проверен полным
  round-trip Serialize→Deserialize→Serialize с восстановлением геометрии и
  типизированными отказами для malformed/unknown kind.

### Замер после партии 4

| Крейт | Исходно | П.1 | П.2 | П.3 | П.4 |
| --- | ---: | ---: | ---: | ---: | ---: |
| nurbs-foundation | 78,11 % | 79,21 % | 79,21 % | 87,75 % | **89,62 %** |
| nurbs-geometry | 80,24 % | 86,73 % | 86,75 % | 88,76 % | **92,24 %** |
| nurbs-intersect | 80,23 % | 80,23 % | 85,55 % | 85,55 % | **86,22 %** |
| nurbs-numerics | 88,98 % | 91,98 % | 91,98 % | 92,01 % | **92,01 %** |
| **Итого** | **80,17 %** | **82,26 %** | **83,35 %** | **87,97 %** | **89,68 %** |

Функции: 79,71 % → 82,38 % → 83,12 % → 88,80 % → **91,02 %**.
Регионы: 78,71 % → 80,33 % → 81,10 % → 85,29 % → **87,04 %**.
Файлов с нулевым покрытием: 30 → 16 → 15 → 1 → **1** (тот же `#[cfg(test)]`-
хелпер). Суммарно покрыто **+3 548 строк** относительно исходного замера
(партия 4: +598). Накопительно относительно исходного замера: 129 новых
тестовых функций, 6 870 строк тестов в 12 файлах.

### Остаточные слабые места и `nurbs-core`

Файлы < 60 %: `distance/curve_distance/serialization.rs` (50 %, 6 строк),
`distance/surface_distance/serialization.rs` (50 %, 6 строк — покрыт только
inherent `to_value`, не trait-вызов), `foundation/approximate_edits.rs` (50 %),
`foundation/certificates/serialization.rs` (55 %),
`distance/homogeneous_net/exact.rs` (59 %). Они добиваются партией 5.

Отдельный блок — `nurbs-core` (≈321 тыс. строк, ≈4,9 тыс. тестов): в текущий
замер не входит. Инструментальный прогон его unit-тестов не уложился в
разумное время (36+ CPU-минут без завершения из-за тяжёлых proof-тестов),
поэтому замер будет строиться по выбранным интеграционным таргетам и/или по
партиционированному прогону. Это осознанно отложено на следующую партию.


## Партия 5: сертификаты, точные тождества, остаточные правки

| Файл тестов | Тестов | Строк |
| --- | ---: | ---: |
| `crates/nurbs-foundation/tests/excessive_foundation_certificate_residual_contracts.rs` | 7 (6 native + 1 codec) | 600 |
| дополнение `excessive_foundation_codec_contracts.rs` | +1 | +39 |

- **Сертификаты кривых.** Проверены все достижимые классы регулярности:
  `certified_regular` (Bounds, отделённая производная), `singular`
  (тождественно нулевая производная постоянной кривой), `unresolved`
  (симметричное складывание, чётный корень в середине), и
  `Subdivision`-ветка: конструкция с нулями x′(3/4) и y′(1/4), где ни одна
  компонента не отделена на всём спане, но обе половины сертифицируются
  (сериализуется `method`, `subdivisionDepth`, `children`). Периодический
  сертификат публикует период.
- **Сертификаты поверхностей.** `certified_planar_regular` (плоский патч с
  выровненными угловыми нормалями), `certified_regular` (бикубический график),
  `singular_or_unresolved` (патч с вырожденным ребром), и полностью вырожденная
  поверхность: угловые нормали недоступны, локализация вырождается в
  изолированные особые точки (`isolated_singular_point` с parameterBox/point/
  normalNumeratorBounds) или явный unresolved-остаток.
- **Точные интервальные тождества** (`ExactIdentities`): нулевые слагаемые,
  нулевые/единичные множители, равные константы, нулевые числители и
  единичные знаменатели дают точные границы; невыразимые/нулевые знаменатели
  возвращают типизированную ошибку.
- **Остаточные approximate-edit отчёты:** пакетное удаление узлов кривой
  (greedy, удалённый узел, откат при нулевом бюджете), осевое и двумерное
  greedy-удаление узлов поверхности, удаление явного набора узлов, понижение
  степени поверхности, rebuild-отчёты и их rebuild-evidence, а также
  отказы: периодический источник, NaN/отрицательный бюджет, недопустимые
  степени/счётчики, отсутствующий узел.
- **Trait-маршрут сериализации расстояний:** `value_codec::Serialize`-вызовы
  для `CurveDistance`/`SurfaceDistance` дают ровно тот же `Value`, что и
  inherent `to_value`, закрывая вторую половину обоих serialization-файлов.

### Замер после партии 5

| Крейт | Исходно | П.1 | П.2 | П.3 | П.4 | П.5 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| nurbs-foundation | 78,11 % | 79,21 % | 79,21 % | 87,75 % | 89,62 % | **91,45 %** |
| nurbs-geometry | 80,24 % | 86,73 % | 86,75 % | 88,76 % | 92,24 % | 92,24 % |
| nurbs-intersect | 80,23 % | 80,23 % | 85,55 % | 85,55 % | 86,22 % | 86,22 % |
| nurbs-numerics | 88,98 % | 91,98 % | 91,98 % | 92,01 % | 92,01 % | 92,01 % |
| **Итого** | **80,17 %** | **82,26 %** | **83,35 %** | **87,97 %** | **89,68 %** | **90,59 %** |

Функции: 79,71 % → 82,38 % → 83,12 % → 88,80 % → 91,02 % → **91,73 %**.
Регионы: 78,71 % → 80,33 % → 81,10 % → 85,29 % → 87,04 % → **87,81 %**.
Файлов с нулевым покрытием: **1** (тот же `#[cfg(test)]`-хелпер).
Суммарно покрыто **+3 865 строк** относительно исходного замера
(партия 5: +317). Накопительно: 131 тестовая функция, 7 509 строк тестов.

### Что дальше (крупные остатки)

Файлы 60–80 % (`geometry/bounds`, `geometry/surface/construction`,
`reparameterization_residual`, `numerics/bernstein_*`,
`periodic_edits/serialization`, `curve_point_identity`, `bounded_rational`,
`homogeneous_net`, `surface_projection/serialization`, `queries/surface_plane`,
`analytic_ss_component`, `parameter_mapping`, `radial_bounds`,
`curve_surface_distance`) — цели партии 6.

**`nurbs-core`** (≈321 тыс. строк, ≈4,9 тыс. тестов) по-прежнему вне замера.
Два инструментальных прогона (`--lib`, затем с `--skip` тяжёлых модулей)
не завершились за разумное время: существующие proof-тесты даже в
отфильтрованном unit-сьюте занимают десятки CPU-минут. Нужен отдельный
длинный партиционированный прогон (как CI serial-partition) в фоне;
он запланирован как отдельная задача следующей партии, а до тех пор
избыточные интеграционные тесты `nurbs-core` добавляются параллельно.


## Партия 6: первый блок `nurbs-core`

| Файл тестов | Тестов | Строк |
| --- | ---: | ---: |
| `crates/nurbs-core/tests/excessive_public_kernel_contracts.rs` | 8 | 655 |

Первая партия избыточных тестов самого крупного крейта библиотеки. Все
контракты проверяются второй независимой формулировкой поверх существующего
сьюта:

- **Примитивы и пути.** `line`/`polyline` (точные параметризации, вершины на
  равномерных параметрах, закрытая ломаная, отказы), `bezier` с оракулом
  Бернштейна для полиномиального и рационального случаев, `compose` (равные
  подынтервалы, воспроизведение каждого источника, отказы), `quadratic_patch`.
- **Коники через `nurbs_core::primitives`.** Окружность/дуги/квадранты,
  аффинный эллипс через определяющее уравнение в собственном репере,
  парабола/гипербола по локусам, `conic_rho` (интерполяция плеча,
  ρ=1/2 → ожидаемая точка), `conic_osculating` (точка/касательная/кривизна
  через d1×d2).
- **Поверхности вращения.** Цилиндр (постоянный радиус + высота), конусный
  фрустум (линейный закон радиуса), сфера (расстояние до центра), эллипсоид
  (нормированное неявное уравнение), эллиптический тор (неявное уравнение по
  большой/малой полуосям); все сетки берут домены из knot-векторов, а не из
  предположений о параметризации.
- **Длины и их обращение.** `curve_measure::length` для прямой/полилинии/
  рациональной окружности (замкнутая граница содержит аналитическую длину),
  `point_at_length` (остаток, границы префикса), `divide_by_length`
  (монотонные параметры, последний параметр на конце домена), плюс отказы по
  бюджету/толерансу/цели.
- **Инверсия точки.** Для точек на кривой параметр восстанавливается на
  нескольких участках, фиксируются критерии расстояния/ортогональности и
  причины остановки; отдельно граничная точка, внешняя точка и отказы.
- **Тесселяция.** Кривая: непрерывное покрытие домена сегментами, невязка и
  явный `WorkLimit` при малом бюджете. Поверхность: индексы треугольников в
  диапазоне, параметры соответствуют точкам, явный `WorkLimit` при малом
  бюджете.
- **Расстояние кривых.** Интервал содержит точное смещение, параметры лежат в
  доменах, пересекающиеся отрезки дают нулевой интервал; отказы по
  толерансу/бюджету/размерности.

### Замер `nurbs-core`

Проверен способ накопления: инструментированный lib уже собран в
`target/llvm-cov`, а прогон одного интеграционного таргета
(`kernel_invariants`) даёт всего **0.30 %** исходников `nurbs-core`
(651/220 374 строк) — ожидаемо, потому что сьют раздроблен на ~1 130 тестовых
файлов. Поэтому в фоне запущен полный unit-прогон
`cargo llvm-cov -p nurbs-core --lib -- --test-threads=4` (job сохраняет
`/tmp/nurbs-core-cov-full.json`); он выполняется как межраундовая задача.
Промежуточный вывод: покрытие `nurbs-core` нельзя получить дешёвым частичным
прогоном — нужен полный (unit + выбранные интеграционные таргеты), что и
запланировано на следующие партии.

### Замер после партии 6

Младшие крейты не менялись с партии 5 (итого **90,59 %** строк, **91,73 %**
функций, **87,81 %** регионов, 1 нулевой файл). Добавлена первая партия
`nurbs-core`: накопительно 139 тестовых функций, ~8 160 строк тестов в
16 файлах.


## Партия 7: конструкции поверхностей, bounds, UV-identity, алгебра Бернштейна

| Файл тестов | Тестов | Строк |
| --- | ---: | ---: |
| `crates/nurbs-geometry/tests/excessive_construction_contracts.rs` | 7 | 468 |
| `crates/nurbs-numerics/tests/excessive_bernstein_algebra_contracts.rs` | 6 | 250 |

- **Конструкции поверхностей.** `loft`/`ruled_surface`/`Surface::ruled_surface`
  проверены как билинейная интерполяция секций (V-концы — исходные кривые,
  промежуточные значения — выпуклая комбинация), `loft_aligned` — на разных
  доменах/степенях (нормировка в [0,1], точное повышение степени), `extrude` —
  как точный перенос профиля, `revolve` — постоянный радиус профиля и
  угловой сектор (полный и четверть оборота), `sweep` — сложение смещения
  пути с профилем. Отказы: несовместимые секции, 2D-входы, нулевые
  векторы/оси/углы.
- **Bounds.** `bounds::union` — множество-операция над 2D/3D/точечными
  боксами; отказы: пусто, разные размерности, NaN, обратный порядок, 2049
  боксов.
- **Точная UV-идентичность.** `curve_point_identity::verify` на равных
  определениях (Equal), других параметрах, сдвинутой геометрии, рациональной
  кривой, периодическом сторадже (None) и отказах (3D, NaN, превышение
  MAX_WORK).
- **Алгебра Бернштейна.** `choose`/`binomials` сверены с треугольником
  Паскаля (точные до 48, outward после 50 с симметрией); `mul` — законы
  произведения полиномов (t·t=t², константы, потолок степени 256);
  `bernstein_tensor` — производные по обеим осям, произведение с единицей,
  вычитание, потолок степени; `evaluate_line`/`evaluate` — замкнутые значения
  и интервальная параметризация; `basis_on`/`reconstruct`/`reconstruct_tensor`
  — точные коэффициенты квадратичного полинома, воспроизведение через
  независимую оценку, outward-расширение при неопределённых сэмплах,
  бюджеты работы и отказы (дубли/вне домена/несовпадение форм).

### Замер после партии 7

| Крейт | Исходно | П.5 | П.7 |
| --- | ---: | ---: | ---: |
| nurbs-foundation | 78,11 % | 91,45 % | 91,45 % |
| nurbs-geometry | 80,24 % | 92,24 % | **93,92 %** |
| nurbs-intersect | 80,23 % | 86,22 % | 86,22 % |
| nurbs-numerics | 88,98 % | 92,01 % | **94,13 %** |
| **Итого** | **80,17 %** | **90,59 %** | **91,14 %** |

Функции: 91,73 % → **92,51 %**. Регионы: 87,81 % → **88,30 %**.
Файлов с нулевым покрытием: **1** (тест-хелпер). Суммарно покрыто
**+4 179 строк** к исходному замеру (партия 7: +193).

`nurbs-core`: фоновый unit-замер продолжает выполняться (тяжёлые proof-тесты,
4 потока); результат будет зафиксирован, как только прогон завершится.

### Остаточные файлы (<80 %), следующая партия

`reparameterization_residual` (63 %), `periodic_edits/serialization` (69 %),
`queries/codec` (73 %), `curve_point_identity` (73 %), `bounded_rational`
(73 %), `homogeneous_net` (74 %), `surface_projection/serialization` (75 %),
`queries/surface_plane` (75 %), `common/projection` (76 %),
`analytic_ss_component` (76 %), `reparameterization_retention` (78 %),
`parameter_mapping` (78 %), `radial_bounds` (79 %), `curve_surface_distance`
(79 %), `geometry` (80 %).


## Партия 8: параметрические карты, retention, радиальные и дистанционные сертификаты

| Файл тестов | Тестов | Строк |
| --- | ---: | ---: |
| `crates/nurbs-foundation/tests/excessive_parameter_mapping_contracts.rs` | 8 (5 native + 3 codec) | 620 |
| `crates/nurbs-foundation/tests/excessive_distance_radial_contracts.rs` | 5 | 376 |

- **Карты параметров.** Кусочно-монотонные карты сертифицируются только при
  положительной производной, непрерывных домене/образе и согласованных
 composition-факторах; рациональная карта проверена против независимого
  рационального Bézier-оракула (`source_parameter`), материализация — против
  `source(map(u))` на плотной сетке, композиция — по дереву
  `MappingTree::Composition`. Отказы: разрывы, убывание, пустые куски,
  неверные веса/концы, range вне домена кривой.
- **Möbius-репараметризация.** Идентичность и масштаб `t = 2s` проверены по
  закрытому закону `t = (a·s+b)/(c·s+d)` и сертифицированному `deviation`;
  отказы: нулевой определитель, полюс знаменателя в домене, убывающая карта,
  NaN.
- **Нормализация концевых весов.** После отчёта первый вес равен 1, последний
  совпадает с ним с точностью 1e-12, образ совпадает с источником по закону
  Möbius; периодический сторадж отклоняется.
- **Retention (codec).** Принятие точного degree-elevated образа, явный
  `mismatch` при искажённой середине, исчерпание бюджета без принятия,
  отказы по бюджету/толерансу/периодичности/выходу range; surface-section
  retention проверен на точной изо-кривой и 2D-отказе.
- **Радиальные сертификаты.** `radius_bounds`/`axis_radius_bounds`/
  `piecewise_axis_radius_bounds` сверены с плотно выборочными радиусами
  (плоский патч, полная кратность внутреннего узла, ограничение по патчам),
  `axis_separation_lower` — на z-разнесённых пластинах (консервативная, но
  положительная нижняя граница), `curve_radius_error` — на рациональной
  четверть-окружности с номинальным окном радиуса, с `None` для
  мультиспановой окружности и контрактом отказов.
- **Дистанция кривая–поверхность.** Интервал содержит аналитическое
  расстояние 3 для линии над плоскостью и ноль для пересечения; параметры в
  доменах, точки конечны; отказы по толерансу/бюджету/размерности.
- **Однородные сети.** `surface_net`/`surface_net_on_bernstein`/
  `surface_net_on` воспроизводят контрольные данные плоского патча,
  `restrict_hull` содержит все углы запрошенного прямоугольника; ограничение
  вне спана отклоняется.

### Замер после партии 8

| Крейт | Исходно | П.7 | **П.8** |
| --- | ---: | ---: | ---: |
| nurbs-foundation | 78,11 % | 91,45 % | **93,21 %** |
| nurbs-geometry | 80,24 % | 93,92 % | 93,92 % |
| nurbs-intersect | 80,23 % | 86,22 % | 86,22 % |
| nurbs-numerics | 88,98 % | 94,13 % | 94,13 % |
| **Итого** | **80,17 %** | **91,14 %** | **92,02 %** |

Функции: 92,51 % → **93,40 %**. Регионы: 88,30 % → **89,06 %**.
Файлов с нулевым покрытием: **1** (тест-хелпер). Суммарно покрыто
**+4 486 строк** к исходному замеру (партия 8: +307).
Накопительно: 165 тестовых функций, 10 060 строк тестов.

`nurbs-core`: фоновый unit-замер продолжается (уже >30 CPU-минут;
тяжёлые proof-тесты ядра). Он будет завершён как межраундовая задача, после
чего per-file покрытие `nurbs-core` попадёт в следующую партию.

### Остаточные файлы (<80 %)

`periodic_edits/serialization` (69 %), `queries/codec` (73 %),
`curve_point_identity` (73 %), `bounded_rational` (73 %),
`surface_projection/serialization` (75 %), `queries/surface_plane` (75 %),
`common/projection` (76 %), `analytic_ss_component` (76 %),
`curve_surface_distance` (79 %), `geometry` (80 %).


## Партия 9: сечения поверхностей, расширенная аналитическая матрица, остатки codec

| Файл тестов | Тестов | Строк |
| --- | ---: | ---: |
| `crates/nurbs-intersect/tests/excessive_surface_section_contracts.rs` | 6 | 398 |
| `crates/nurbs-intersect/tests/excessive_analytic_matrix_contracts.rs` | 7 | 386 |
| дополнение `excessive_intersect_codec_contracts.rs` | +2 | +140 |

- **`surface_plane`.** Транспонированный путь (U линейна, V квадратична),
  рациональный ruled-патч с процедурной трассой, точечный контакт в углу
  (`x+y=2`), общая неаффинная поверхность с явными unresolved-боксами,
  инволюция `transpose_surface`/`swap_trace`/`surface_domain`, серая зона
  `surface_surface` (coplanar/separated/vertical) и отказы по опциям.
- **Аналитическая матрица вне замороженных страт.** Косые/параллельные/
  наклонные сечения цилиндра, параллельные оси и наклонные плоскости конуса,
  вложенные/почти касательные сферы, неравные/касательные параллельные
  цилиндры, off-axis и cap-пересечения цилиндр/сфера, перпендикулярные и
  совпадающие конусы, близкие торы и неэкваториальные плоскости тора.
  Каждый `Complete`-отчёт проходит `verify_complete_report`, каждый
  `Incomplete` — `verify_incomplete_refusal`; дискриминаторы компонент
  (Empty/Circle/Point/TangentLine/Line) проверены на замороженных случаях.
- **Остатки codec.** `CurveRuledSurfaceComponent` Point/Overlap,
  `OverlapCorrespondence` (MobiusV/AffineU, samples), null-correspondence,
  `Report<CurveRuledSurfaceComponent>`, `CurveSurfaceComponent::Overlap`,
  `CurveSegmentComponent::Overlap`, полный round-trip `SurfaceTrace::Ruled`/
  `RuledU` и malformed-payload отказ.

### Замер после партии 9

| Крейт | Исходно | П.8 | **П.9** |
| --- | ---: | ---: | ---: |
| nurbs-foundation | 78,11 % | 93,21 % | 93,21 % |
| nurbs-geometry | 80,24 % | 93,92 % | 93,92 % |
| nurbs-intersect | 80,23 % | 86,22 % | **88,28 %** |
| nurbs-numerics | 88,98 % | 94,13 % | 94,13 % |
| **Итого** | **80,17 %** | **92,02 %** | **92,44 %** |

Функции: 93,40 % → **93,51 %**. Регионы: 89,06 % → **89,45 %**.
Файлов с нулевым покрытием: **1** (тест-хелпер). Суммарно покрыто
**+4 633 строки** к исходному замеру (партия 9: +147).
Накопительно: 180 тестовых функций, 11 053 строки тестов.

`nurbs-core`: фоновый unit-замер продолжается (>41 CPU-минут). До завершения
он остаётся межраундовой задачей; если к следующей партии не завершится,
будет заменён на быстрый частичный замер с `--skip` тяжёлых модулей и
отдельным длинным прогоном для интеграционных таргетов.

### Остаточные файлы (<80 %)

`periodic_edits/serialization` (69 %), `curve_point_identity` (73 %),
`bounded_rational` (73 %), `surface_projection/serialization` (75 %),
`common/projection` (76 %), `curve_surface_distance` (79 %), `geometry` (80 %).

## Воспроизведение

```sh
# Тесты партии 1 (default и codec-режим numerics)
cargo test --locked --manifest-path crates/Cargo.toml -p nurbs-geometry --test excessive_basis_span_contracts
cargo test --locked --manifest-path crates/Cargo.toml -p nurbs-geometry --test excessive_geometry_edits_contracts
cargo test --locked --manifest-path crates/Cargo.toml -p nurbs-foundation --test excessive_foundation_edit_contracts
cargo test --locked --manifest-path crates/Cargo.toml -p nurbs-numerics --test excessive_numerics_contracts
cargo test --locked --manifest-path crates/Cargo.toml -p nurbs-numerics --features codec --test excessive_numerics_contracts
cargo test --locked --manifest-path crates/Cargo.toml -p nurbs-intersect --test excessive_analytic_contracts
cargo test --locked --manifest-path crates/Cargo.toml -p nurbs-intersect --test excessive_query_contracts
cargo test --locked --manifest-path crates/Cargo.toml -p nurbs-foundation --test excessive_foundation_projection_contracts
cargo test --locked --manifest-path crates/Cargo.toml -p nurbs-foundation --features codec --test excessive_foundation_codec_contracts
cargo test --locked --manifest-path crates/Cargo.toml -p nurbs-core --test excessive_public_kernel_contracts
cargo test --locked --manifest-path crates/Cargo.toml -p nurbs-geometry --test excessive_construction_contracts
cargo test --locked --manifest-path crates/Cargo.toml -p nurbs-numerics --test excessive_bernstein_algebra_contracts
cargo test --locked --manifest-path crates/Cargo.toml -p nurbs-foundation --test excessive_parameter_mapping_contracts
cargo test --locked --manifest-path crates/Cargo.toml -p nurbs-foundation --features codec --test excessive_parameter_mapping_contracts
cargo test --locked --manifest-path crates/Cargo.toml -p nurbs-foundation --test excessive_distance_radial_contracts
cargo test --locked --manifest-path crates/Cargo.toml -p nurbs-intersect --test excessive_surface_section_contracts
cargo test --locked --manifest-path crates/Cargo.toml -p nurbs-intersect --test excessive_analytic_matrix_contracts
cargo test --locked --manifest-path crates/Cargo.toml -p nurbs-intersect --test excessive_intersect_codec_contracts
cargo test --locked --manifest-path crates/Cargo.toml -p nurbs-geometry --features codec --test excessive_geometry_codec_contracts
cargo test --locked --manifest-path crates/Cargo.toml -p nurbs-foundation --test excessive_foundation_conic_periodic_contracts
cargo test --locked --manifest-path crates/Cargo.toml -p nurbs-geometry --test excessive_exact_segment_contracts
cargo test --locked --manifest-path crates/Cargo.toml -p nurbs-intersect --test excessive_intersect_codec_contracts
cargo test --locked --manifest-path crates/Cargo.toml -p nurbs-foundation --test excessive_foundation_certificate_residual_contracts
cargo test --locked --manifest-path crates/Cargo.toml -p nurbs-foundation --features codec --test excessive_foundation_certificate_residual_contracts
cargo test --locked --manifest-path crates/Cargo.toml -p nurbs-foundation --features codec --test excessive_foundation_codec_contracts
cargo test --locked --manifest-path crates/Cargo.toml -p nurbs-core --test excessive_public_kernel_contracts
cargo test --locked --manifest-path crates/Cargo.toml -p nurbs-geometry --test excessive_construction_contracts
cargo test --locked --manifest-path crates/Cargo.toml -p nurbs-numerics --test excessive_bernstein_algebra_contracts
cargo test --locked --manifest-path crates/Cargo.toml -p nurbs-foundation --test excessive_parameter_mapping_contracts
cargo test --locked --manifest-path crates/Cargo.toml -p nurbs-foundation --features codec --test excessive_parameter_mapping_contracts
cargo test --locked --manifest-path crates/Cargo.toml -p nurbs-foundation --test excessive_distance_radial_contracts
cargo test --locked --manifest-path crates/Cargo.toml -p nurbs-intersect --test excessive_surface_section_contracts
cargo test --locked --manifest-path crates/Cargo.toml -p nurbs-intersect --test excessive_analytic_matrix_contracts
cargo test --locked --manifest-path crates/Cargo.toml -p nurbs-intersect --test excessive_intersect_codec_contracts

# Замер покрытия (нужен rustup component add llvm-tools-preview --toolchain nightly-2026-12-04)
cd crates && CARGO_TARGET_DIR=$PWD/target/llvm-cov \
  cargo llvm-cov --locked -p nurbs-numerics -p nurbs-geometry \
  -p nurbs-foundation -p nurbs-intersect --tests --json \
  --output-path /tmp/nurbs-small-cov.json
```

Сводки замера: `coverage-before.json`, `coverage-after-batch1.json`.
Лог тестов: `batch1-tests.log` (22 + 16 + 9 + 11 + 12 = 70 запусков тестов,
0 отказов).

## Ограничения

- Замер ведётся в debug-профиле инструментированной сборки; он не заменяет
  релизную квалификацию и не является сертификатом времени выполнения.
- `llvm-cov` сообщает `N functions have mismatched data` при инкрементальном
  слиянии профилей между пересборками; на зачёт строк это не влияет, но при
  следующем замере нужен чистый прогон (`cargo llvm-cov clean`).
- Покрытие собственных сьютов ≠ покрытие библиотеки в целом: значительная часть
  foundation/geometry-кода исполняется тестами `nurbs-core`, которые в этот
  замер не входят. Объединённый замер — отдельная задача.

## План следующих партий (цель: избыточное покрытие всей библиотеки)

1. `nurbs-intersect`: остатки — `queries/codec` поверхностей, `nurbs_ss`/
   `refuse`/`as_uniform_bicubic` (16→15 нулевых файлов на 4 крейта).
2. `nurbs-foundation`: проекции кривой/поверхности (`common/projection`,
   `surface_projection`), cloude fitting и clearance/restrict_net.
3. Codec-обёртки foundation/geometry через публичные `*_report`-пары.
4. `nurbs-core`: партии по крупным подсистемам (exact_geometry, editing,
   intersection, sweeps, trimming) + объединённый замер с сьютом `nurbs-core`.
5. Партия 6: файлы 60–80 % (`surface/construction`, `bounds`,
   `parameter_mapping`, `radial_bounds`, `queries/surface_plane`,
   `analytic_ss_component`, `bernstein_*`).
6. `nurbs-core`: завершить фоновый unit-замер, подключить выбранные
   интеграционные таргеты через `--no-report`-накопление и продолжить партии
   избыточных тестов (editing, analysis, join, trim, sweeps).
7. Партия 10: остаточные файлы <80 % (`periodic_edits/serialization`,
   `curve_point_identity`, `bounded_rational`,
   `surface_projection/serialization`, `common/projection`,
   `curve_surface_distance`).
8. `nurbs-core`: завершить/заменить фоновый замер и первая крупная партия
   тестов по подсистемам.
9. Целевое состояние: ≥95 % строк и функций в каждом крейте собственного сьюта,
   ≥98 % объединённого покрытия библиотеки, зелёные default и codec-прогоны.
