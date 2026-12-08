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

## Воспроизведение

```sh
# Тесты партии 1 (default и codec-режим numerics)
cargo test --locked --manifest-path crates/Cargo.toml -p nurbs-geometry --test excessive_basis_span_contracts
cargo test --locked --manifest-path crates/Cargo.toml -p nurbs-geometry --test excessive_geometry_edits_contracts
cargo test --locked --manifest-path crates/Cargo.toml -p nurbs-foundation --test excessive_foundation_edit_contracts
cargo test --locked --manifest-path crates/Cargo.toml -p nurbs-numerics --test excessive_numerics_contracts
cargo test --locked --manifest-path crates/Cargo.toml -p nurbs-numerics --features codec --test excessive_numerics_contracts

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

1. `nurbs-intersect`: аналитические пары, `nurbs_ss`/refuse, coverage-verifier,
   predicate-evidence, `queries/codec` (сейчас 16 нулевых файлов на 4 крейта).
2. `nurbs-foundation`: проекции кривой/поверхности (`common/projection`,
   `surface_projection`), cloude fitting и clearance/restrict_net.
3. Codec-обёртки foundation/geometry через публичные `*_report`-пары.
4. `nurbs-core`: партии по крупным подсистемам (exact_geometry, editing,
   intersection, sweeps, trimming) + объединённый замер с сьютом `nurbs-core`.
5. Целевое состояние: ≥95 % строк и функций в каждом крейте собственного сьюта,
   ≥98 % объединённого покрытия библиотеки, зелёные default и codec-прогоны.
