# AP203 NIST. Прогон через геометрический маршрут

Срез 14 декабря 2026 года · REA 6.8.0 · [Сводка с хешами и исходами](matrix.json)

Прогон всех 16 оригиналов AP203 (11 `geometry only` + 5 `with PMI`) через
`cad_step::import_step_geometry`. Команда повтора из корня проекта:

```sh
cargo run --offline --locked --manifest-path crates/Cargo.toml -p cad-step \
  --example ap203_corpus -- tmp/nist-corpus/files/NIST-PMI-STEP-Files
```

Результат: открывается **1 из 16** — `AP203 geometry only/nist_ftc_11_asme1_rb.stp`
(тело с 6 гранями, [тест](../../../../../crates/cad-step/tests/ap203_geometry.rs)).
Остальные 15 сохранены с именем, SHA-256 и причиной отказа; первопричины по
семействам:

- объявленная неопределённость вне диапазона B-rep-допуска (5 файлов);
- недостижимый `REPRESENTATION_RELATIONSHIP` в AP203 with PMI (5 файлов);
- точечные геометрические отказы: вершина вне LINE, заливка pcurve,
  параллельные направления AXIS2, EDGE_CURVE без SURFACE_CURVE/SEAM_CURVE,
  неименованные границы без UV-вложения.

Числа этого прогона не являются оценкой полноты AP203: каждый файл —
отдельный случай со своим первым отказом. Повтор после исправлений создаёт
новый `matrix.json`.
