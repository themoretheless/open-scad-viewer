# Ещё 100 необходимых возможностей NURBS/Rust

Продолжение нумерации после исходного чек-листа 1100. Каждый пункт имеет публичный Rust API и отдельный содержательный тест.

Статус: **100 реализовано, 100 focused-тестов пройдены**. Численные выборки, локальные кандидаты и оценки погрешности не выдаются за непрерывные сертификаты; это различие закреплено в типах и документации API.

## 1101–1125. Геометрические запросы и дифференциальный анализ

Модуль: `nurbs_geometry::practical_queries`; тесты: `crates/nurbs-geometry/tests/practical_queries.rs`.

1. **1101.** Пакетное вычисление jet-производных кривой произвольного порядка — `curve_batch_jets` [реализовано]
2. **1102.** Пакетное вычисление смешанных jet-производных поверхности — `surface_batch_jets` [реализовано]
3. **1103.** Производные кривой непосредственно в однородном пространстве — `curve_homogeneous_jet` [реализовано]
4. **1104.** Производные поверхности непосредственно в однородном пространстве — `surface_homogeneous_jet` [реализовано]
5. **1105.** Локальные габариты одного непустого knot span по активным полюсам — `curve_span_bounds` [реализовано]
6. **1106.** Локальные габариты UV-прямоугольника по перекрывающимся опорам — `surface_patch_bounds` [реализовано]
7. **1107.** Касательные, нормали и кривизна на двух концах кривой — `curve_endpoint_frames` [реализовано]
8. **1108.** Реперы в середине каждого непустого knot span — `curve_span_frames` [реализовано]
9. **1109.** Ортонормированная касательная плоскость с сохранением ориентации — `surface_tangent_plane` [реализовано]
10. **1110.** Первая и вторая фундаментальные формы — `surface_fundamental_forms` [реализовано]
11. **1111.** Нормальная кривизна по произвольному UV-направлению — `surface_normal_curvature` [реализовано]
12. **1112.** Скорость, нормальная и геодезическая кривизна p-curve — `curve_on_surface_measures` [реализовано]
13. **1113.** Полный UV→XYZ Якобиан, метрика Грама и её обратная — `surface_uv_jacobian` [реализовано]
14. **1114.** Диагностика стационарности, анизотропии и близкой сингулярности — `surface_singularity_diagnostics` [реализовано]
15. **1115.** Разворачивание параметра периодической кривой по виткам — `unwrap_periodic_curve_parameter` [реализовано]
16. **1116.** Каноническая UV-точка и сдвиги витков периодической поверхности — `periodic_surface_chart` [реализовано]
17. **1117.** Локальный репер изопараметрической кривой без выделения всей кривой — `iso_curve_frame` [реализовано]
18. **1118.** Ранжированные локальные проекции на кривую со статусами сходимости — `curve_ranked_projections` [реализовано]
19. **1119.** Ранжированные локальные проекции на поверхность со статусами сходимости — `surface_ranked_projections` [реализовано]
20. **1120.** Глобальный enclosure расстояния точка–кривая по hull и вычисленным точкам — `curve_distance_certificate` [реализовано]
21. **1121.** Глобальный enclosure расстояния точка–поверхность по hull и вычисленным точкам — `surface_distance_certificate` [реализовано]
22. **1122.** Адаптивная дискретизация кривой с контролем глубины и хордового отклонения — `curve_adaptive_sampling` [реализовано]
23. **1123.** Наблюдаемый диапазон кривизны кривой, без ложной глобальной гарантии — `curve_sampled_curvature_range` [реализовано]
24. **1124.** Наблюдаемые диапазоны Gaussian/mean curvature поверхности — `surface_sampled_curvature_ranges` [реализовано]
25. **1125.** Сводный отчёт качества поверхности, включая периодические швы — `surface_quality_report` [реализовано]

## 1126–1150. Построение, аппроксимация и редактирование

Модуль: `nurbs_core::practical_operations`; тесты: `crates/nurbs-core/tests/practical_operations.rs`.

26. **1126.** Реверс кривой с одновременным назначением нового домена — `reverse_curve_to_domain` [реализовано]
27. **1127.** Разбиение кривой сразу по нескольким упорядоченным параметрам — `split_curve_at_many` [реализовано]
28. **1128.** Разбиение поверхности по UV-кресту на четыре патча — `split_surface_grid` [реализовано]
29. **1129.** Приведение нескольких кривых к общей степени, домену и узлам — `make_curves_compatible` [реализовано]
30. **1130.** Приведение выбранной оси нескольких поверхностей к общему базису — `make_surface_axes_compatible` [реализовано]
31. **1131.** Ruled surface с автоматическим выбором лучшей ориентации профилей — `ruled_surface_best_orientation` [реализовано]
32. **1132.** Билинейный Coons-патч по четырём ориентированным углам — `bilinear_coons_patch` [реализовано]
33. **1133.** Точный ориентированный рациональный сектор цилиндра — `oriented_cylinder_sector` [реализовано]
34. **1134.** Точный ориентированный рациональный сектор конуса/фрустума — `oriented_cone_frustum_sector` [реализовано]
35. **1135.** Глобальная интерполяция с касательными на концах — `interpolate_curve_with_end_tangents` [реализовано]
36. **1136.** Least-squares fitting кривой с закреплёнными концами — `fit_curve_least_squares_constrained` [реализовано]
37. **1137.** Рациональный fitting с фиксированными весами — `fit_rational_curve_fixed_weights` [реализовано]
38. **1138.** Упрощение кривой с ограничением измеренного отклонения — `simplify_curve_bounded` [реализовано]
39. **1139.** Понижение степени с контролем отклонения — `reduce_curve_degree_bounded` [реализовано]
40. **1140.** Ограниченный ремонт почти совпадающих узлов кривой — `repair_curve_knot_spacing_bounded` [реализовано]
41. **1141.** Локальное смещение контрольного полигона кривой — `localized_curve_displacement` [реализовано]
42. **1142.** Локальная деформация контрольной сетки поверхности — `localized_surface_displacement` [реализовано]
43. **1143.** Ограниченное сплющивание поверхности к плоскости — `flatten_surface_toward_plane` [реализовано]
44. **1144.** Кубические G1-мосты между последовательными кривыми — `bridge_curve_chain_cubic` [реализовано]
45. **1145.** Ruled-мосты между последовательными патчами по выбранной оси — `bridge_surface_row_ruled` [реализовано]
46. **1146.** Проективно корректная проекция контрольного полигона на плоскость — `project_curve_to_plane` [реализовано]
47. **1147.** Зеркальное отражение кривой относительно произвольной плоскости — `mirror_curve_about_plane` [реализовано]
48. **1148.** Зеркальное отражение поверхности относительно произвольной плоскости — `mirror_surface_about_plane` [реализовано]
49. **1149.** Least-squares fitting поверхности с фиксированными углами — `fit_surface_least_squares_fixed_corners` [реализовано]
50. **1150.** Ремонт узлов выбранной оси поверхности с двуосевым аудитом — `repair_surface_knot_spacing_bounded` [реализовано]

## 1151–1175. B-rep диагностика, связность и безопасный ремонт

Модуль: `brep_core::practical_diagnostics`; тесты: `crates/brep-core/tests/practical_diagnostics.rs`.

51. **1151.** Трассировка цепочки владения coedge→loop→face→shell→body — `trace_identity_chain` [реализовано]
52. **1152.** Отчёт о всех использованиях вершины и её окрестности — `vertex_link_report` [реализовано]
53. **1153.** Перечень использований рёбер гранью с ориентациями — `face_edge_use_report` [реализовано]
54. **1154.** Проверка UV- и XYZ-замкнутости loop — `loop_continuity_audit` [реализовано]
55. **1155.** Поиск конфликтов ориентации граней в shell — `shell_orientation_audit` [реализовано]
56. **1156.** Перепись free/manifold/nonmanifold рёбер — `edge_manifold_census` [реализовано]
57. **1157.** Эйлерова характеристика и оценка рода связного shell — `shell_euler_genus_report` [реализовано]
58. **1158.** Поиск коротких рёбер по выборочной длине — `short_edge_diagnostics` [реализовано]
59. **1159.** Поиск малых и тонких UV-граней — `uv_sliver_face_diagnostics` [реализовано]
60. **1160.** Поиск пар свободных концов с малым зазором — `free_edge_gap_candidates` [реализовано]
61. **1161.** Поиск геометрически совпадающих рёбер — `coincident_edge_candidates` [реализовано]
62. **1162.** Аудит same-face seam, ориентации и p-curve residual — `same_face_seam_diagnostics` [реализовано]
63. **1163.** Детерминированный ограниченный план сварки вершин — `bounded_vertex_weld_plan` [реализовано]
64. **1164.** План слияния рёбер после безопасной сварки вершин — `bounded_edge_merge_plan` [реализовано]
65. **1165.** Граф смежности граней с кратностью общих рёбер — `face_adjacency_graph` [реализовано]
66. **1166.** Компоненты связности граней и их размеры — `face_component_report` [реализовано]
67. **1167.** Согласованность декларируемых и вычисленных shell-компонент — `shell_connectivity_report` [реализовано]
68. **1168.** Циклы и открытые цепи свободной границы — `boundary_cycle_report` [реализовано]
69. **1169.** Кандидаты совпадающих носителей граней с sampled residual — `coincident_face_support_candidates` [реализовано]
70. **1170.** Проверка выхода p-curve за естественный UV-домен — `uv_trim_validity_diagnostics` [реализовано]
71. **1171.** Остатки согласования coedge p-curve и 3D edge — `coedge_geometry_residuals` [реализовано]
72. **1172.** Явные typed repair plans для UV-sliver граней — `plan_uv_sliver_repairs` [реализовано]
73. **1173.** Применение только exact-coincident сварки с полной валидацией результата — `apply_verified_vertex_weld` [реализовано]
74. **1174.** Адаптивная длина кривой с честной оценкой сходимости — `adaptive_curve_length` [реализовано]
75. **1175.** Классификация точка–тело с boundary evidence и multi-ray parity — `point_membership_diagnostics` [реализовано]

## 1176–1200. Численная устойчивость и конечные бюджеты

Модуль: `nurbs_numerics::practical_algorithms`; тесты: `crates/nurbs-numerics/tests/practical_algorithms.rs`.

76. **1176.** Компенсированная сумма с outward error bound — `compensated_sum` [реализовано]
77. **1177.** Детерминированное pairwise-суммирование — `deterministic_pairwise_sum` [реализовано]
78. **1178.** Масштабированная устойчивая Евклидова норма — `stable_norm2` [реализовано]
79. **1179.** Online mean/variance без двух проходов — `online_moments` [реализовано]
80. **1180.** Оценка обусловленности скалярного произведения — `dot_condition_estimate` [реализовано]
81. **1181.** Масштабированное решение 2×2 с backward error — `solve_2x2_scaled` [реализовано]
82. **1182.** Масштабированное решение 3×3 с backward error — `solve_3x3_scaled` [реализовано]
83. **1183.** Независимый аудит кандидата решения 2×2 — `backward_error_2x2` [реализовано]
84. **1184.** Линия–плоскость с residual и классами parallel/contained/degenerate — `line_plane_intersection_with_residual` [реализовано]
85. **1185.** Знаковое расстояние до плоскости с нормализацией нормали — `point_plane_signed_distance` [реализовано]
86. **1186.** Тight interval hull конечных наблюдений — `interval_hull` [реализовано]
87. **1187.** Outward interval Horner для полинома — `interval_polynomial` [реализовано]
88. **1188.** Аффинное отображение интервала с округлением наружу — `interval_affine_map` [реализовано]
89. **1189.** Rigorous enclosure нормы по интервальному боксу — `interval_norm2_enclosure` [реализовано]
90. **1190.** Адаптивный Simpson с бюджетами и статусом сходимости — `adaptive_simpson_quadrature` [реализовано]
91. **1191.** Детерминированные наблюдаемые экстремумы на равномерной сетке — `deterministic_sampled_extrema` [реализовано]
92. **1192.** Глобальные границы функции при явно заданной Lipschitz-константе — `lipschitz_sampled_bounds` [реализовано]
93. **1193.** Поиск sign-change brackets и точных нулей без обещания even roots — `scan_sign_change_brackets` [реализовано]
94. **1194.** Бисекция с сохранением enclosure и конечным бюджетом — `bisection_refine` [реализовано]
95. **1195.** Safeguarded Newton с bisection fallback — `safeguarded_newton_refine` [реализовано]
96. **1196.** Диагностика progressing/stagnating/diverging истории residual — `diagnose_residual_history` [реализовано]
97. **1197.** Масштабно-нормированный RMS residual — `normalized_residual_rms` [реализовано]
98. **1198.** Единый критерий приёмки сходимости итерации — `assess_iteration_convergence` [реализовано]
99. **1199.** Fixed-point solver с конечным бюджетом и отчётом — `fixed_point_solve` [реализовано]
100. **1200.** Смешанный absolute/relative tolerance — `scaled_tolerance` [реализовано]

## Проверка

- `cargo test -p nurbs-geometry --test practical_queries`: **25 passed**.
- `cargo test -p nurbs-core --test practical_operations`: **25 passed**.
- `cargo test -p brep-core --test practical_diagnostics`: **25 passed**.
- `cargo test -p nurbs-numerics --test practical_algorithms`: **25 passed**.

Общие ограничения: нет `unsafe`, новых зависимостей, `todo!` или `unimplemented!`; ошибки и неподдержанные случаи возвращаются через typed `Result`. Sampled fitting, residual и convergence reports остаются измерениями на указанных данных, а не universal Hausdorff/topology certificates.

## Дополнительно закрытые частичные пункты

- **1010.** Certified same-surface UV CSG связан с retained 3D B-rep: сохраняются Face/Loop/Coedge, holes, open shells, lineage; split/merge проходят валидацию. Реализованы `boolean_same_surface_uv_retained`, `verify_same_surface_uv_retained`, `replace_face_with_uv_regions` и `merge_same_surface_uv_faces`.
- **1012.** Sheet Boolean больше не является typed-заглушкой: same-carrier intersection/union/difference выполняются с retained sewing; `split_sheet_by_solid` возвращает inside/outside и общие кривые. Sheet/solid поддержан для одной affine planar sheet без отверстий и convex planar solid. Общий криволинейный SSI, поперечные листы, holes, periodic/non-affine sheet/solid и `TrimSolidBySheet` явно отклоняются.
- Проверка retained/same-surface/sheet/seam: **22 focused-теста passed** в текущем интеграционном прогоне; дополнительные retained/seam регрессии агента также пройдены.
