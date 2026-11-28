// Параметрический генератор ПОЛОГО прямоугольного бумажного пакета со складками (стенка 1 мм, печать без поддержек).
// • Чёткий прямоугольный силуэт, раскрытый кверху, с углами нависания <= 21° (без предупреждений о поддержках в Bambu Studio / OrcaSlicer).
// • По умолчанию (vase_solid_stl = false) пакет полый с равномерной 2D/3D стенкой >= 1 мм; для Spiral Vase можно включить vase_solid_stl = true.

/* [Hollow Shell & Vase Mode / Полость и толщина стенки] */
wall_thickness = 1; // [0.4:0.1:3.5] Толщина бумажной стенки пакета (по умолчанию 1 мм), мм
bottom_thickness = 2; // [0.8:0.2:5.0] Толщина плоского дна (2 мм перекрывает донные слои даже для сопла 0.8 мм / слоя 0.56 мм без cantilever), мм
vase_solid_stl = false; // Сплошная болванка без полости специально для слайсеров в режиме Spiral Vase

/* [Bag Dimensions / Прямоугольные габариты пакета] */
width = 116; // [45:1:220] Ширина прямоугольного пакета по фронту (X), мм
depth = 62; // [25:1:150] Глубина прямоугольного пакета по боковине (Y), мм
height = 148; // [50:1:260] Высота пакета (Z), мм
corner_radius = 1.8; // [0.8:0.2:12] Радиус сгиба вертикальных углов (1.5–2 мм — чёткое бумажное ребро), мм

/* [Side Gussets & Folds / Боковые фальцы и сгибы] */
gusset_depth = 14; // [0:0.5:40] Глубина боковых V-образных складок (фальцев) внутрь пакета, мм
bottom_seam_height = 12; // [4:1:35] Высота чёткого прямоугольного коробчатого дна до начала складок, мм
top_pinch_y = -0.05; // [-0.35:0.01:0.55] Раскрытие/сжатие верха по глубине (<0 — чуть раскрыт кверху, >0 — прижат)
top_flare_x = 0.02; // [-0.15:0.01:0.25] Раскрытие пакета кверху по ширине (0.02 — едва заметное раскрытие)
fold_crease_depth = 0.22; // [0:0.05:1.2] Горизонтальная линия сгиба бумаги на корпусе
fold_crease_pos = 0.66; // [0.35:0.02:0.88] Положение горизонтального сгиба по высоте (доля от высоты)

/* [Paper Crinkles & Rim / Фактура бумаги и верхний край] */
crinkle_depth = 1.1; // [0:0.1:6] Лёгкие бумажные заломы на гранях (0 — идеально гладкий прямоугольный пакет), мм
crinkle_twist = 0.9; // [0.2:0.1:2.5] Наклон диагональных заломов по высоте
paper_belly = 0.35; // [0:0.1:8] Прогиб широких стенок (0–0.4 — плоские прямоугольные стенки), мм
top_cuff_height = 10; // [0:1:30] Высота подвёрнутого верхнего манжета пакета, мм (0 — без манжета)
top_cuff_thickness = 0.4; // [0:0.1:2.5] Лёгкий кант верхнего отворота (толщина самой стенки остаётся 1 мм), мм
top_rim_crimp = 0.2; // [0:0.05:1.5] Мелкое рифление обреза крафт-бумаги у верхнего края, мм

/* [Organic Posture & Detail / Осанка и детализация] */
bag_slouch_mm = 0.4; // [0:0.2:8] Отклонение от вертикали (0–0.5 — ровный прямой пакет), мм
bag_twist_deg = 0.4; // [-12:0.2:12] Скручивание кверху (0 — строгая геометрия), °
seed = 7; // [1:1:100] Вариант рисунка бумажных заломов
vertical_bands = 60; // [20:10:60] Число слоёв сетки по высоте (60 — максимум деталей, 20 — быстрый предпросмотр)

n_z = max(20, min(60, round(vertical_bands / 10) * 10));
eff_wall = min(wall_thickness, width * 0.18, depth * 0.18);
eff_floor = min(bottom_thickness, height * 0.20);
base_zone = max(eff_floor + 2, bottom_seam_height);

module emit_final(po_g, pi_g, fo_g, fi_g) {
  pts_out = concat(
    len(po_g)>0?po_g[0]:[], len(po_g)>1?po_g[1]:[], len(po_g)>2?po_g[2]:[], len(po_g)>3?po_g[3]:[],
    len(po_g)>4?po_g[4]:[], len(po_g)>5?po_g[5]:[], len(po_g)>6?po_g[6]:[]
  );
  fo0 = len(fo_g)>0?fo_g[0]:[]; fo1 = len(fo_g)>1?fo_g[1]:[]; fo2 = len(fo_g)>2?fo_g[2]:[];
  fo3 = len(fo_g)>3?fo_g[3]:[]; fo4 = len(fo_g)>4?fo_g[4]:[]; fo5 = len(fo_g)>5?fo_g[5]:[];
  fo6 = len(fo_g)>6?fo_g[6]:[];

  bot_cx = (pts_out[9][0] + pts_out[37][0]) / 2;
  bot_cy = (pts_out[9][1] + pts_out[37][1]) / 2;
  top_out = n_z * 56;

  if (vase_solid_stl) {
    top_cx = (pts_out[top_out + 9][0] + pts_out[top_out + 37][0]) / 2;
    top_cy = (pts_out[top_out + 9][1] + pts_out[top_out + 37][1]) / 2;
    pts_s = concat(pts_out, [[bot_cx, bot_cy, 0], [top_cx, top_cy, height]]);
    bot_out_c = (n_z + 1) * 56;
    top_out_c = bot_out_c + 1;
    caps_s = [[bot_out_c,0,1],[bot_out_c,1,2],[bot_out_c,2,3],[bot_out_c,3,4],[bot_out_c,4,5],[bot_out_c,5,6],[bot_out_c,6,7],[bot_out_c,7,8],[bot_out_c,8,9],[bot_out_c,9,10],[bot_out_c,10,11],[bot_out_c,11,12],[bot_out_c,12,13],[bot_out_c,13,14],[bot_out_c,14,15],[bot_out_c,15,16],[bot_out_c,16,17],[bot_out_c,17,18],[bot_out_c,18,19],[bot_out_c,19,20],[bot_out_c,20,21],[bot_out_c,21,22],[bot_out_c,22,23],[bot_out_c,23,24],[bot_out_c,24,25],[bot_out_c,25,26],[bot_out_c,26,27],[bot_out_c,27,28],[bot_out_c,28,29],[bot_out_c,29,30],[bot_out_c,30,31],[bot_out_c,31,32],[bot_out_c,32,33],[bot_out_c,33,34],[bot_out_c,34,35],[bot_out_c,35,36],[bot_out_c,36,37],[bot_out_c,37,38],[bot_out_c,38,39],[bot_out_c,39,40],[bot_out_c,40,41],[bot_out_c,41,42],[bot_out_c,42,43],[bot_out_c,43,44],[bot_out_c,44,45],[bot_out_c,45,46],[bot_out_c,46,47],[bot_out_c,47,48],[bot_out_c,48,49],[bot_out_c,49,50],[bot_out_c,50,51],[bot_out_c,51,52],[bot_out_c,52,53],[bot_out_c,53,54],[bot_out_c,54,55],[bot_out_c,55,0],[top_out_c,top_out+1,top_out+0],[top_out_c,top_out+2,top_out+1],[top_out_c,top_out+3,top_out+2],[top_out_c,top_out+4,top_out+3],[top_out_c,top_out+5,top_out+4],[top_out_c,top_out+6,top_out+5],[top_out_c,top_out+7,top_out+6],[top_out_c,top_out+8,top_out+7],[top_out_c,top_out+9,top_out+8],[top_out_c,top_out+10,top_out+9],[top_out_c,top_out+11,top_out+10],[top_out_c,top_out+12,top_out+11],[top_out_c,top_out+13,top_out+12],[top_out_c,top_out+14,top_out+13],[top_out_c,top_out+15,top_out+14],[top_out_c,top_out+16,top_out+15],[top_out_c,top_out+17,top_out+16],[top_out_c,top_out+18,top_out+17],[top_out_c,top_out+19,top_out+18],[top_out_c,top_out+20,top_out+19],[top_out_c,top_out+21,top_out+20],[top_out_c,top_out+22,top_out+21],[top_out_c,top_out+23,top_out+22],[top_out_c,top_out+24,top_out+23],[top_out_c,top_out+25,top_out+24],[top_out_c,top_out+26,top_out+25],[top_out_c,top_out+27,top_out+26],[top_out_c,top_out+28,top_out+27],[top_out_c,top_out+29,top_out+28],[top_out_c,top_out+30,top_out+29],[top_out_c,top_out+31,top_out+30],[top_out_c,top_out+32,top_out+31],[top_out_c,top_out+33,top_out+32],[top_out_c,top_out+34,top_out+33],[top_out_c,top_out+35,top_out+34],[top_out_c,top_out+36,top_out+35],[top_out_c,top_out+37,top_out+36],[top_out_c,top_out+38,top_out+37],[top_out_c,top_out+39,top_out+38],[top_out_c,top_out+40,top_out+39],[top_out_c,top_out+41,top_out+40],[top_out_c,top_out+42,top_out+41],[top_out_c,top_out+43,top_out+42],[top_out_c,top_out+44,top_out+43],[top_out_c,top_out+45,top_out+44],[top_out_c,top_out+46,top_out+45],[top_out_c,top_out+47,top_out+46],[top_out_c,top_out+48,top_out+47],[top_out_c,top_out+49,top_out+48],[top_out_c,top_out+50,top_out+49],[top_out_c,top_out+51,top_out+50],[top_out_c,top_out+52,top_out+51],[top_out_c,top_out+53,top_out+52],[top_out_c,top_out+54,top_out+53],[top_out_c,top_out+55,top_out+54],[top_out_c,top_out+0,top_out+55]];
    fcs_s = concat(fo0, fo1, fo2, fo3, fo4, fo5, fo6, caps_s);
    polyhedron(points = pts_s, faces = fcs_s, convexity = 14);
  } else {
    pts_in = concat(
      len(pi_g)>0?pi_g[0]:[], len(pi_g)>1?pi_g[1]:[], len(pi_g)>2?pi_g[2]:[], len(pi_g)>3?pi_g[3]:[],
      len(pi_g)>4?pi_g[4]:[], len(pi_g)>5?pi_g[5]:[], len(pi_g)>6?pi_g[6]:[]
    );
    fi0 = len(fi_g)>0?fi_g[0]:[]; fi1 = len(fi_g)>1?fi_g[1]:[]; fi2 = len(fi_g)>2?fi_g[2]:[];
    fi3 = len(fi_g)>3?fi_g[3]:[]; fi4 = len(fi_g)>4?fi_g[4]:[]; fi5 = len(fi_g)>5?fi_g[5]:[];
    fi6 = len(fi_g)>6?fi_g[6]:[];

    bot_in_cx = (pts_in[9][0] + pts_in[37][0]) / 2;
    bot_in_cy = (pts_in[9][1] + pts_in[37][1]) / 2;
    in_off = (n_z + 1) * 56;
    top_in = in_off + n_z * 56;
    bot_out_c = 2 * (n_z + 1) * 56;
    bot_in_c = bot_out_c + 1;
    pts_h = concat(pts_out, pts_in, [[bot_cx, bot_cy, 0], [bot_in_cx, bot_in_cy, eff_floor]]);
    caps_h = [[bot_out_c,0,1],[bot_out_c,1,2],[bot_out_c,2,3],[bot_out_c,3,4],[bot_out_c,4,5],[bot_out_c,5,6],[bot_out_c,6,7],[bot_out_c,7,8],[bot_out_c,8,9],[bot_out_c,9,10],[bot_out_c,10,11],[bot_out_c,11,12],[bot_out_c,12,13],[bot_out_c,13,14],[bot_out_c,14,15],[bot_out_c,15,16],[bot_out_c,16,17],[bot_out_c,17,18],[bot_out_c,18,19],[bot_out_c,19,20],[bot_out_c,20,21],[bot_out_c,21,22],[bot_out_c,22,23],[bot_out_c,23,24],[bot_out_c,24,25],[bot_out_c,25,26],[bot_out_c,26,27],[bot_out_c,27,28],[bot_out_c,28,29],[bot_out_c,29,30],[bot_out_c,30,31],[bot_out_c,31,32],[bot_out_c,32,33],[bot_out_c,33,34],[bot_out_c,34,35],[bot_out_c,35,36],[bot_out_c,36,37],[bot_out_c,37,38],[bot_out_c,38,39],[bot_out_c,39,40],[bot_out_c,40,41],[bot_out_c,41,42],[bot_out_c,42,43],[bot_out_c,43,44],[bot_out_c,44,45],[bot_out_c,45,46],[bot_out_c,46,47],[bot_out_c,47,48],[bot_out_c,48,49],[bot_out_c,49,50],[bot_out_c,50,51],[bot_out_c,51,52],[bot_out_c,52,53],[bot_out_c,53,54],[bot_out_c,54,55],[bot_out_c,55,0],[bot_in_c,in_off+1,in_off+0],[bot_in_c,in_off+2,in_off+1],[bot_in_c,in_off+3,in_off+2],[bot_in_c,in_off+4,in_off+3],[bot_in_c,in_off+5,in_off+4],[bot_in_c,in_off+6,in_off+5],[bot_in_c,in_off+7,in_off+6],[bot_in_c,in_off+8,in_off+7],[bot_in_c,in_off+9,in_off+8],[bot_in_c,in_off+10,in_off+9],[bot_in_c,in_off+11,in_off+10],[bot_in_c,in_off+12,in_off+11],[bot_in_c,in_off+13,in_off+12],[bot_in_c,in_off+14,in_off+13],[bot_in_c,in_off+15,in_off+14],[bot_in_c,in_off+16,in_off+15],[bot_in_c,in_off+17,in_off+16],[bot_in_c,in_off+18,in_off+17],[bot_in_c,in_off+19,in_off+18],[bot_in_c,in_off+20,in_off+19],[bot_in_c,in_off+21,in_off+20],[bot_in_c,in_off+22,in_off+21],[bot_in_c,in_off+23,in_off+22],[bot_in_c,in_off+24,in_off+23],[bot_in_c,in_off+25,in_off+24],[bot_in_c,in_off+26,in_off+25],[bot_in_c,in_off+27,in_off+26],[bot_in_c,in_off+28,in_off+27],[bot_in_c,in_off+29,in_off+28],[bot_in_c,in_off+30,in_off+29],[bot_in_c,in_off+31,in_off+30],[bot_in_c,in_off+32,in_off+31],[bot_in_c,in_off+33,in_off+32],[bot_in_c,in_off+34,in_off+33],[bot_in_c,in_off+35,in_off+34],[bot_in_c,in_off+36,in_off+35],[bot_in_c,in_off+37,in_off+36],[bot_in_c,in_off+38,in_off+37],[bot_in_c,in_off+39,in_off+38],[bot_in_c,in_off+40,in_off+39],[bot_in_c,in_off+41,in_off+40],[bot_in_c,in_off+42,in_off+41],[bot_in_c,in_off+43,in_off+42],[bot_in_c,in_off+44,in_off+43],[bot_in_c,in_off+45,in_off+44],[bot_in_c,in_off+46,in_off+45],[bot_in_c,in_off+47,in_off+46],[bot_in_c,in_off+48,in_off+47],[bot_in_c,in_off+49,in_off+48],[bot_in_c,in_off+50,in_off+49],[bot_in_c,in_off+51,in_off+50],[bot_in_c,in_off+52,in_off+51],[bot_in_c,in_off+53,in_off+52],[bot_in_c,in_off+54,in_off+53],[bot_in_c,in_off+55,in_off+54],[bot_in_c,in_off+0,in_off+55],[top_out+0,top_in+0,top_in+1],[top_out+0,top_in+1,top_out+1],[top_out+1,top_in+1,top_in+2],[top_out+1,top_in+2,top_out+2],[top_out+2,top_in+2,top_in+3],[top_out+2,top_in+3,top_out+3],[top_out+3,top_in+3,top_in+4],[top_out+3,top_in+4,top_out+4],[top_out+4,top_in+4,top_in+5],[top_out+4,top_in+5,top_out+5],[top_out+5,top_in+5,top_in+6],[top_out+5,top_in+6,top_out+6],[top_out+6,top_in+6,top_in+7],[top_out+6,top_in+7,top_out+7],[top_out+7,top_in+7,top_in+8],[top_out+7,top_in+8,top_out+8],[top_out+8,top_in+8,top_in+9],[top_out+8,top_in+9,top_out+9],[top_out+9,top_in+9,top_in+10],[top_out+9,top_in+10,top_out+10],[top_out+10,top_in+10,top_in+11],[top_out+10,top_in+11,top_out+11],[top_out+11,top_in+11,top_in+12],[top_out+11,top_in+12,top_out+12],[top_out+12,top_in+12,top_in+13],[top_out+12,top_in+13,top_out+13],[top_out+13,top_in+13,top_in+14],[top_out+13,top_in+14,top_out+14],[top_out+14,top_in+14,top_in+15],[top_out+14,top_in+15,top_out+15],[top_out+15,top_in+15,top_in+16],[top_out+15,top_in+16,top_out+16],[top_out+16,top_in+16,top_in+17],[top_out+16,top_in+17,top_out+17],[top_out+17,top_in+17,top_in+18],[top_out+17,top_in+18,top_out+18],[top_out+18,top_in+18,top_in+19],[top_out+18,top_in+19,top_out+19],[top_out+19,top_in+19,top_in+20],[top_out+19,top_in+20,top_out+20],[top_out+20,top_in+20,top_in+21],[top_out+20,top_in+21,top_out+21],[top_out+21,top_in+21,top_in+22],[top_out+21,top_in+22,top_out+22],[top_out+22,top_in+22,top_in+23],[top_out+22,top_in+23,top_out+23],[top_out+23,top_in+23,top_in+24],[top_out+23,top_in+24,top_out+24],[top_out+24,top_in+24,top_in+25],[top_out+24,top_in+25,top_out+25],[top_out+25,top_in+25,top_in+26],[top_out+25,top_in+26,top_out+26],[top_out+26,top_in+26,top_in+27],[top_out+26,top_in+27,top_out+27],[top_out+27,top_in+27,top_in+28],[top_out+27,top_in+28,top_out+28],[top_out+28,top_in+28,top_in+29],[top_out+28,top_in+29,top_out+29],[top_out+29,top_in+29,top_in+30],[top_out+29,top_in+30,top_out+30],[top_out+30,top_in+30,top_in+31],[top_out+30,top_in+31,top_out+31],[top_out+31,top_in+31,top_in+32],[top_out+31,top_in+32,top_out+32],[top_out+32,top_in+32,top_in+33],[top_out+32,top_in+33,top_out+33],[top_out+33,top_in+33,top_in+34],[top_out+33,top_in+34,top_out+34],[top_out+34,top_in+34,top_in+35],[top_out+34,top_in+35,top_out+35],[top_out+35,top_in+35,top_in+36],[top_out+35,top_in+36,top_out+36],[top_out+36,top_in+36,top_in+37],[top_out+36,top_in+37,top_out+37],[top_out+37,top_in+37,top_in+38],[top_out+37,top_in+38,top_out+38],[top_out+38,top_in+38,top_in+39],[top_out+38,top_in+39,top_out+39],[top_out+39,top_in+39,top_in+40],[top_out+39,top_in+40,top_out+40],[top_out+40,top_in+40,top_in+41],[top_out+40,top_in+41,top_out+41],[top_out+41,top_in+41,top_in+42],[top_out+41,top_in+42,top_out+42],[top_out+42,top_in+42,top_in+43],[top_out+42,top_in+43,top_out+43],[top_out+43,top_in+43,top_in+44],[top_out+43,top_in+44,top_out+44],[top_out+44,top_in+44,top_in+45],[top_out+44,top_in+45,top_out+45],[top_out+45,top_in+45,top_in+46],[top_out+45,top_in+46,top_out+46],[top_out+46,top_in+46,top_in+47],[top_out+46,top_in+47,top_out+47],[top_out+47,top_in+47,top_in+48],[top_out+47,top_in+48,top_out+48],[top_out+48,top_in+48,top_in+49],[top_out+48,top_in+49,top_out+49],[top_out+49,top_in+49,top_in+50],[top_out+49,top_in+50,top_out+50],[top_out+50,top_in+50,top_in+51],[top_out+50,top_in+51,top_out+51],[top_out+51,top_in+51,top_in+52],[top_out+51,top_in+52,top_out+52],[top_out+52,top_in+52,top_in+53],[top_out+52,top_in+53,top_out+53],[top_out+53,top_in+53,top_in+54],[top_out+53,top_in+54,top_out+54],[top_out+54,top_in+54,top_in+55],[top_out+54,top_in+55,top_out+55],[top_out+55,top_in+55,top_in+0],[top_out+55,top_in+0,top_out+0]];
    fcs_h = concat(fo0, fo1, fo2, fo3, fo4, fo5, fo6, fi0, fi1, fi2, fi3, fi4, fi5, fi6, caps_h);
    polyhedron(points = pts_h, faces = fcs_h, convexity = 16);
  }
}

module paper_bag_vase(iz, sub, gpo, gpi, gfo, gfi, po_g, pi_g, fo_g, fi_g) {
  if (iz > n_z) {
    emit_final(
      len(gpo)>0 ? concat(po_g, [gpo]) : po_g,
      (vase_solid_stl || len(gpi)==0) ? pi_g : concat(pi_g, [gpi]),
      len(gfo)>0 ? concat(fo_g, [gfo]) : fo_g,
      (vase_solid_stl || len(gfi)==0) ? fi_g : concat(fi_g, [gfi])
    );
  } else {
    a_t = iz / n_z;
    a_zo = a_t * height;
    // Match Z_in == Z_out identically above the vertical rectangular base zone so sloped gusset ramps have ZERO Z-lag!
    a_zi = (a_zo < base_zone) ? (eff_floor + a_zo * (base_zone - eff_floor) / base_zone) : a_zo;
    // Gentle self-supporting gusset entry ramp (max slope <= 21 deg < 30 deg Bambu Studio cantilever threshold!)
    g_span = max(36, gusset_depth * 3.4, height * 0.34);
    a_gr = min(1, max(0, (a_zo - bottom_seam_height) / g_span));
    a_gs = 0.32 * a_gr + 0.68 * a_gr * a_gr * (3 - 2 * a_gr);
    a_tt = min(1, max(0, (a_t - 0.45) / 0.55));
    a_tsm = a_tt * a_tt * (3 - 2 * a_tt);
    a_cd = (a_t - fold_crease_pos) / 0.085;
    a_cw = exp(-a_cd * a_cd);
    a_hw = (width / 2) * (1 + top_flare_x * a_tsm - 0.012 * a_cw);
    a_hd = max(8, (depth / 2) * (1 - top_pinch_y * a_tsm - 0.06 * fold_crease_depth * a_cw));
    a_cr = min(corner_radius, a_hw * 0.35, a_hd * 0.42);
    a_gin = min(a_hw * 0.70, max(0, gusset_depth * a_gs * max(0.55, 1 - 0.25 * top_flare_x * a_tsm + 0.35 * top_pinch_y * a_tsm + 0.10 * fold_crease_depth * a_cw)));
    // Compensate BOTH XY flank angle (0.88 span on hd-0.92*cr), Z ramp slope, and 4% chord margin so 2D slicer wall is >= 1.02 mm everywhere!
    eff_w2d = eff_wall * 1.04;
    g_ydom = max(6, 0.88 * (a_hd - 0.92 * a_cr));
    z_slope = (a_gr > 0 && a_gr < 1) ? (gusset_depth * 1.34 / g_span) : 0;
    a_gcomp = eff_w2d * (sqrt(1 + (a_gin * a_gin) / (g_ydom * g_ydom) + z_slope * z_slope) - 1);
    a_hwi = max(4, a_hw - eff_w2d);
    a_hdi = max(4, a_hd - eff_w2d);
    a_cri = max(0.35, a_cr - eff_w2d);
    a_bel = paper_belly * sin(a_t * 180) * (1 - 0.35 * a_tsm);
    a_crk = crinkle_depth * min(1, a_zo / 10) * (0.75 + 0.30 * sin(a_t * 240 + seed * 37) + 0.28 * a_cw * fold_crease_depth);
    a_ct = min(1, max(0, (a_zo - (height - top_cuff_height)) / max(3.5, top_cuff_thickness * 3.2, top_cuff_height * 0.42)));
    a_cuf = (top_cuff_height > 0 && top_cuff_thickness > 0) ? (top_cuff_thickness * a_ct * a_ct * (3 - 2 * a_ct)) : 0;
    a_rt = min(1, max(0, (a_t - 0.80) / 0.20));
    a_crm = top_rim_crimp * a_rt * a_rt;
    a_p1 = a_t * 200 * crinkle_twist + seed * 53;
    a_p2 = a_t * 300 * crinkle_twist + seed * 97 + 35 * sin(a_t * 180);
    a_p3 = a_t * 450 * crinkle_twist + seed * 149;
    a_tw = bag_twist_deg * a_t * a_t;
    a_tc = cos(a_tw);
    a_ts = sin(a_tw);
    a_sx = bag_slouch_mm * sin(a_t * 155 + seed * 29) * a_t;
    a_sy = bag_slouch_mm * 0.7 * sin(a_t * 210 + seed * 71) * a_t - fold_crease_depth * 1.4 * a_cw;
    w0=a_crk*0.18*(0.52*(1-2*abs(sin(0+a_p1)))+0.32*(2*abs(sin(0-a_p2))-1)+0.16*sin(0+a_p3))+a_crm*sin(0); d0=w0+a_cuf; xo0=-a_hw+(0.073)*a_cr+(-0.927)*d0; yo0=-a_hd+(0.625)*a_cr+(-0.375)*d0; xi0=-a_hwi+(0.073)*a_cri+(-0.927)*d0; yi0=-a_hdi+(0.625)*a_cri+(-0.375)*d0;
    w1=a_crk*0.18*(0.52*(1-2*abs(sin(19.3+a_p1)))+0.32*(2*abs(sin(32.1-a_p2))-1)+0.16*sin(57.9+a_p3))+a_crm*sin(180); d1=w1+a_cuf; xo1=-a_hw+(0.625)*a_cr+(-0.375)*d1; yo1=-a_hd+(0.073)*a_cr+(-0.927)*d1; xi1=-a_hwi+(0.625)*a_cri+(-0.375)*d1; yi1=-a_hdi+(0.073)*a_cri+(-0.927)*d1;
    w2=a_crk*0.35*(0.52*(1-2*abs(sin(38.6+a_p1)))+0.32*(2*abs(sin(64.3-a_p2))-1)+0.16*sin(115.7+a_p3))+a_crm*sin(360); d2=w2+a_cuf; xo2=-0.929*(a_hw-a_cr); yo2=-a_hd-0.051*a_bel-d2; xi2=-0.929*(a_hwi-a_cri); yi2=-a_hdi-0.051*a_bel-d2;
    w3=a_crk*0.54*(0.52*(1-2*abs(sin(57.9+a_p1)))+0.32*(2*abs(sin(96.4-a_p2))-1)+0.16*sin(173.6+a_p3))+a_crm*sin(540); d3=w3+a_cuf; xo3=-0.786*(a_hw-a_cr); yo3=-a_hd-0.237*a_bel-d3; xi3=-0.786*(a_hwi-a_cri); yi3=-a_hdi-0.237*a_bel-d3;
    w4=a_crk*0.69*(0.52*(1-2*abs(sin(77.1+a_p1)))+0.32*(2*abs(sin(128.6-a_p2))-1)+0.16*sin(231.4+a_p3))+a_crm*sin(720); d4=w4+a_cuf; xo4=-0.643*(a_hw-a_cr); yo4=-a_hd-0.449*a_bel-d4; xi4=-0.643*(a_hwi-a_cri); yi4=-a_hdi-0.449*a_bel-d4;
    w5=a_crk*0.81*(0.52*(1-2*abs(sin(96.4+a_p1)))+0.32*(2*abs(sin(160.7-a_p2))-1)+0.16*sin(289.3+a_p3))+a_crm*sin(900); d5=w5+a_cuf; xo5=-0.5*(a_hw-a_cr); yo5=-a_hd-0.65*a_bel-d5; xi5=-0.5*(a_hwi-a_cri); yi5=-a_hdi-0.65*a_bel-d5;
    w6=a_crk*0.9*(0.52*(1-2*abs(sin(115.7+a_p1)))+0.32*(2*abs(sin(192.9-a_p2))-1)+0.16*sin(347.1+a_p3))+a_crm*sin(1080); d6=w6+a_cuf; xo6=-0.357*(a_hw-a_cr); yo6=-a_hd-0.815*a_bel-d6; xi6=-0.357*(a_hwi-a_cri); yi6=-a_hdi-0.815*a_bel-d6;
    w7=a_crk*0.97*(0.52*(1-2*abs(sin(135+a_p1)))+0.32*(2*abs(sin(225-a_p2))-1)+0.16*sin(405+a_p3))+a_crm*sin(1260); d7=w7+a_cuf; xo7=-0.214*(a_hw-a_cr); yo7=-a_hd-0.932*a_bel-d7; xi7=-0.214*(a_hwi-a_cri); yi7=-a_hdi-0.932*a_bel-d7;
    w8=a_crk*1*(0.52*(1-2*abs(sin(154.3+a_p1)))+0.32*(2*abs(sin(257.1-a_p2))-1)+0.16*sin(462.9+a_p3))+a_crm*sin(1440); d8=w8+a_cuf; xo8=-0.071*(a_hw-a_cr); yo8=-a_hd-0.992*a_bel-d8; xi8=-0.071*(a_hwi-a_cri); yi8=-a_hdi-0.992*a_bel-d8;
    w9=a_crk*1*(0.52*(1-2*abs(sin(173.6+a_p1)))+0.32*(2*abs(sin(289.3-a_p2))-1)+0.16*sin(520.7+a_p3))+a_crm*sin(1620); d9=w9+a_cuf; xo9=0.071*(a_hw-a_cr); yo9=-a_hd-0.992*a_bel-d9; xi9=0.071*(a_hwi-a_cri); yi9=-a_hdi-0.992*a_bel-d9;
    w10=a_crk*0.97*(0.52*(1-2*abs(sin(192.9+a_p1)))+0.32*(2*abs(sin(321.4-a_p2))-1)+0.16*sin(578.6+a_p3))+a_crm*sin(1800); d10=w10+a_cuf; xo10=0.214*(a_hw-a_cr); yo10=-a_hd-0.932*a_bel-d10; xi10=0.214*(a_hwi-a_cri); yi10=-a_hdi-0.932*a_bel-d10;
    w11=a_crk*0.9*(0.52*(1-2*abs(sin(212.1+a_p1)))+0.32*(2*abs(sin(353.6-a_p2))-1)+0.16*sin(636.4+a_p3))+a_crm*sin(1980); d11=w11+a_cuf; xo11=0.357*(a_hw-a_cr); yo11=-a_hd-0.815*a_bel-d11; xi11=0.357*(a_hwi-a_cri); yi11=-a_hdi-0.815*a_bel-d11;
    w12=a_crk*0.81*(0.52*(1-2*abs(sin(231.4+a_p1)))+0.32*(2*abs(sin(385.7-a_p2))-1)+0.16*sin(694.3+a_p3))+a_crm*sin(2160); d12=w12+a_cuf; xo12=0.5*(a_hw-a_cr); yo12=-a_hd-0.65*a_bel-d12; xi12=0.5*(a_hwi-a_cri); yi12=-a_hdi-0.65*a_bel-d12;
    w13=a_crk*0.69*(0.52*(1-2*abs(sin(250.7+a_p1)))+0.32*(2*abs(sin(417.9-a_p2))-1)+0.16*sin(752.1+a_p3))+a_crm*sin(2340); d13=w13+a_cuf; xo13=0.643*(a_hw-a_cr); yo13=-a_hd-0.449*a_bel-d13; xi13=0.643*(a_hwi-a_cri); yi13=-a_hdi-0.449*a_bel-d13;
    w14=a_crk*0.54*(0.52*(1-2*abs(sin(270+a_p1)))+0.32*(2*abs(sin(450-a_p2))-1)+0.16*sin(810+a_p3))+a_crm*sin(2520); d14=w14+a_cuf; xo14=0.786*(a_hw-a_cr); yo14=-a_hd-0.237*a_bel-d14; xi14=0.786*(a_hwi-a_cri); yi14=-a_hdi-0.237*a_bel-d14;
    w15=a_crk*0.35*(0.52*(1-2*abs(sin(289.3+a_p1)))+0.32*(2*abs(sin(482.1-a_p2))-1)+0.16*sin(867.9+a_p3))+a_crm*sin(2700); d15=w15+a_cuf; xo15=0.929*(a_hw-a_cr); yo15=-a_hd-0.051*a_bel-d15; xi15=0.929*(a_hwi-a_cri); yi15=-a_hdi-0.051*a_bel-d15;
    w16=a_crk*0.18*(0.52*(1-2*abs(sin(308.6+a_p1)))+0.32*(2*abs(sin(514.3-a_p2))-1)+0.16*sin(925.7+a_p3))+a_crm*sin(2880); d16=w16+a_cuf; xo16=a_hw+(-0.625)*a_cr+(0.375)*d16; yo16=-a_hd+(0.073)*a_cr+(-0.927)*d16; xi16=a_hwi+(-0.625)*a_cri+(0.375)*d16; yi16=-a_hdi+(0.073)*a_cri+(-0.927)*d16;
    w17=a_crk*0.18*(0.52*(1-2*abs(sin(327.9+a_p1)))+0.32*(2*abs(sin(546.4-a_p2))-1)+0.16*sin(983.6+a_p3))+a_crm*sin(3060); d17=w17+a_cuf; xo17=a_hw+(-0.073)*a_cr+(0.927)*d17; yo17=-a_hd+(0.625)*a_cr+(-0.375)*d17; xi17=a_hwi+(-0.073)*a_cri+(0.927)*d17; yi17=-a_hdi+(0.625)*a_cri+(-0.375)*d17;
    w18=a_crk*0.3*(0.52*(1-2*abs(sin(347.1+a_p1)))+0.32*(2*abs(sin(578.6-a_p2))-1)+0.16*sin(1041.4+a_p3))+a_crm*sin(3240); d18=w18+a_cuf; xo18=a_hw+(0)*a_gin+d18; yo18=-0.9*a_hd+(0.828)*a_cr; xi18=a_hwi+(0)*a_gin-0*a_gcomp+d18; yi18=-0.9*a_hdi+(0.828)*a_cri;
    w19=a_crk*0.42*(0.52*(1-2*abs(sin(366.4+a_p1)))+0.32*(2*abs(sin(610.7-a_p2))-1)+0.16*sin(1099.3+a_p3))+a_crm*sin(3420); d19=w19+a_cuf; xo19=a_hw+(-0.2045)*a_gin+d19; yo19=-0.7*a_hd+(0.644)*a_cr; xi19=a_hwi+(-0.2045)*a_gin-1*a_gcomp+d19; yi19=-0.7*a_hd+(0.644)*a_cr;
    w20=a_crk*0.53*(0.52*(1-2*abs(sin(385.7+a_p1)))+0.32*(2*abs(sin(642.9-a_p2))-1)+0.16*sin(1157.1+a_p3))+a_crm*sin(3600); d20=w20+a_cuf; xo20=a_hw+(-0.4318)*a_gin+d20; yo20=-0.5*a_hd+(0.46)*a_cr; xi20=a_hwi+(-0.4318)*a_gin-1*a_gcomp+d20; yi20=-0.5*a_hd+(0.46)*a_cr;
    w21=a_crk*0.64*(0.52*(1-2*abs(sin(405+a_p1)))+0.32*(2*abs(sin(675-a_p2))-1)+0.16*sin(1215+a_p3))+a_crm*sin(3780); d21=w21+a_cuf; xo21=a_hw+(-0.6591)*a_gin+d21; yo21=-0.3*a_hd+(0.276)*a_cr; xi21=a_hwi+(-0.6591)*a_gin-1*a_gcomp+d21; yi21=-0.3*a_hd+(0.276)*a_cr;
    w22=a_crk*0.75*(0.52*(1-2*abs(sin(424.3+a_p1)))+0.32*(2*abs(sin(707.1-a_p2))-1)+0.16*sin(1272.9+a_p3))+a_crm*sin(3960); d22=w22+a_cuf; xo22=a_hw+(-0.8864)*a_gin+d22; yo22=-0.1*a_hd+(0.092)*a_cr; xi22=a_hwi+(-0.8864)*a_gin-1*a_gcomp+d22; yi22=-0.1*a_hd+(0.092)*a_cr;
    w23=a_crk*0.74*(0.52*(1-2*abs(sin(443.6+a_p1)))+0.32*(2*abs(sin(739.3-a_p2))-1)+0.16*sin(1330.7+a_p3))+a_crm*sin(4140); d23=w23+a_cuf; xo23=a_hw+(-0.8864)*a_gin+d23; yo23=0.1*a_hd+(-0.092)*a_cr; xi23=a_hwi+(-0.8864)*a_gin-1*a_gcomp+d23; yi23=0.1*a_hd+(-0.092)*a_cr;
    w24=a_crk*0.64*(0.52*(1-2*abs(sin(462.9+a_p1)))+0.32*(2*abs(sin(771.4-a_p2))-1)+0.16*sin(1388.6+a_p3))+a_crm*sin(4320); d24=w24+a_cuf; xo24=a_hw+(-0.6591)*a_gin+d24; yo24=0.3*a_hd+(-0.276)*a_cr; xi24=a_hwi+(-0.6591)*a_gin-1*a_gcomp+d24; yi24=0.3*a_hd+(-0.276)*a_cr;
    w25=a_crk*0.53*(0.52*(1-2*abs(sin(482.1+a_p1)))+0.32*(2*abs(sin(803.6-a_p2))-1)+0.16*sin(1446.4+a_p3))+a_crm*sin(4500); d25=w25+a_cuf; xo25=a_hw+(-0.4318)*a_gin+d25; yo25=0.5*a_hd+(-0.46)*a_cr; xi25=a_hwi+(-0.4318)*a_gin-1*a_gcomp+d25; yi25=0.5*a_hd+(-0.46)*a_cr;
    w26=a_crk*0.42*(0.52*(1-2*abs(sin(501.4+a_p1)))+0.32*(2*abs(sin(835.7-a_p2))-1)+0.16*sin(1504.3+a_p3))+a_crm*sin(4680); d26=w26+a_cuf; xo26=a_hw+(-0.2045)*a_gin+d26; yo26=0.7*a_hd+(-0.644)*a_cr; xi26=a_hwi+(-0.2045)*a_gin-1*a_gcomp+d26; yi26=0.7*a_hd+(-0.644)*a_cr;
    w27=a_crk*0.31*(0.52*(1-2*abs(sin(520.7+a_p1)))+0.32*(2*abs(sin(867.9-a_p2))-1)+0.16*sin(1562.1+a_p3))+a_crm*sin(4860); d27=w27+a_cuf; xo27=a_hw+(0)*a_gin+d27; yo27=0.9*a_hd+(-0.828)*a_cr; xi27=a_hwi+(0)*a_gin-0*a_gcomp+d27; yi27=0.9*a_hdi+(-0.828)*a_cri;
    w28=a_crk*0.18*(0.52*(1-2*abs(sin(540+a_p1)))+0.32*(2*abs(sin(900-a_p2))-1)+0.16*sin(1620+a_p3))+a_crm*sin(5040); d28=w28+a_cuf; xo28=a_hw+(-0.073)*a_cr+(0.927)*d28; yo28=a_hd+(-0.625)*a_cr+(0.375)*d28; xi28=a_hwi+(-0.073)*a_cri+(0.927)*d28; yi28=a_hdi+(-0.625)*a_cri+(0.375)*d28;
    w29=a_crk*0.18*(0.52*(1-2*abs(sin(559.3+a_p1)))+0.32*(2*abs(sin(932.1-a_p2))-1)+0.16*sin(1677.9+a_p3))+a_crm*sin(5220); d29=w29+a_cuf; xo29=a_hw+(-0.625)*a_cr+(0.375)*d29; yo29=a_hd+(-0.073)*a_cr+(0.927)*d29; xi29=a_hwi+(-0.625)*a_cri+(0.375)*d29; yi29=a_hdi+(-0.073)*a_cri+(0.927)*d29;
    w30=a_crk*0.35*(0.52*(1-2*abs(sin(578.6+a_p1)))+0.32*(2*abs(sin(964.3-a_p2))-1)+0.16*sin(1735.7+a_p3))+a_crm*sin(5400); d30=w30+a_cuf; xo30=0.929*(a_hw-a_cr); yo30=a_hd+0.051*a_bel+d30; xi30=0.929*(a_hwi-a_cri); yi30=a_hdi+0.051*a_bel+d30;
    w31=a_crk*0.54*(0.52*(1-2*abs(sin(597.9+a_p1)))+0.32*(2*abs(sin(996.4-a_p2))-1)+0.16*sin(1793.6+a_p3))+a_crm*sin(5580); d31=w31+a_cuf; xo31=0.786*(a_hw-a_cr); yo31=a_hd+0.237*a_bel+d31; xi31=0.786*(a_hwi-a_cri); yi31=a_hdi+0.237*a_bel+d31;
    w32=a_crk*0.69*(0.52*(1-2*abs(sin(617.1+a_p1)))+0.32*(2*abs(sin(1028.6-a_p2))-1)+0.16*sin(1851.4+a_p3))+a_crm*sin(5760); d32=w32+a_cuf; xo32=0.643*(a_hw-a_cr); yo32=a_hd+0.449*a_bel+d32; xi32=0.643*(a_hwi-a_cri); yi32=a_hdi+0.449*a_bel+d32;
    w33=a_crk*0.81*(0.52*(1-2*abs(sin(636.4+a_p1)))+0.32*(2*abs(sin(1060.7-a_p2))-1)+0.16*sin(1909.3+a_p3))+a_crm*sin(5940); d33=w33+a_cuf; xo33=0.5*(a_hw-a_cr); yo33=a_hd+0.65*a_bel+d33; xi33=0.5*(a_hwi-a_cri); yi33=a_hdi+0.65*a_bel+d33;
    w34=a_crk*0.9*(0.52*(1-2*abs(sin(655.7+a_p1)))+0.32*(2*abs(sin(1092.9-a_p2))-1)+0.16*sin(1967.1+a_p3))+a_crm*sin(6120); d34=w34+a_cuf; xo34=0.357*(a_hw-a_cr); yo34=a_hd+0.815*a_bel+d34; xi34=0.357*(a_hwi-a_cri); yi34=a_hdi+0.815*a_bel+d34;
    w35=a_crk*0.97*(0.52*(1-2*abs(sin(675+a_p1)))+0.32*(2*abs(sin(1125-a_p2))-1)+0.16*sin(2025+a_p3))+a_crm*sin(6300); d35=w35+a_cuf; xo35=0.214*(a_hw-a_cr); yo35=a_hd+0.932*a_bel+d35; xi35=0.214*(a_hwi-a_cri); yi35=a_hdi+0.932*a_bel+d35;
    w36=a_crk*1*(0.52*(1-2*abs(sin(694.3+a_p1)))+0.32*(2*abs(sin(1157.1-a_p2))-1)+0.16*sin(2082.9+a_p3))+a_crm*sin(6480); d36=w36+a_cuf; xo36=0.071*(a_hw-a_cr); yo36=a_hd+0.992*a_bel+d36; xi36=0.071*(a_hwi-a_cri); yi36=a_hdi+0.992*a_bel+d36;
    w37=a_crk*1*(0.52*(1-2*abs(sin(713.6+a_p1)))+0.32*(2*abs(sin(1189.3-a_p2))-1)+0.16*sin(2140.7+a_p3))+a_crm*sin(6660); d37=w37+a_cuf; xo37=-0.071*(a_hw-a_cr); yo37=a_hd+0.992*a_bel+d37; xi37=-0.071*(a_hwi-a_cri); yi37=a_hdi+0.992*a_bel+d37;
    w38=a_crk*0.97*(0.52*(1-2*abs(sin(732.9+a_p1)))+0.32*(2*abs(sin(1221.4-a_p2))-1)+0.16*sin(2198.6+a_p3))+a_crm*sin(6840); d38=w38+a_cuf; xo38=-0.214*(a_hw-a_cr); yo38=a_hd+0.932*a_bel+d38; xi38=-0.214*(a_hwi-a_cri); yi38=a_hdi+0.932*a_bel+d38;
    w39=a_crk*0.9*(0.52*(1-2*abs(sin(752.1+a_p1)))+0.32*(2*abs(sin(1253.6-a_p2))-1)+0.16*sin(2256.4+a_p3))+a_crm*sin(7020); d39=w39+a_cuf; xo39=-0.357*(a_hw-a_cr); yo39=a_hd+0.815*a_bel+d39; xi39=-0.357*(a_hwi-a_cri); yi39=a_hdi+0.815*a_bel+d39;
    w40=a_crk*0.81*(0.52*(1-2*abs(sin(771.4+a_p1)))+0.32*(2*abs(sin(1285.7-a_p2))-1)+0.16*sin(2314.3+a_p3))+a_crm*sin(7200); d40=w40+a_cuf; xo40=-0.5*(a_hw-a_cr); yo40=a_hd+0.65*a_bel+d40; xi40=-0.5*(a_hwi-a_cri); yi40=a_hdi+0.65*a_bel+d40;
    w41=a_crk*0.69*(0.52*(1-2*abs(sin(790.7+a_p1)))+0.32*(2*abs(sin(1317.9-a_p2))-1)+0.16*sin(2372.1+a_p3))+a_crm*sin(7380); d41=w41+a_cuf; xo41=-0.643*(a_hw-a_cr); yo41=a_hd+0.449*a_bel+d41; xi41=-0.643*(a_hwi-a_cri); yi41=a_hdi+0.449*a_bel+d41;
    w42=a_crk*0.54*(0.52*(1-2*abs(sin(810+a_p1)))+0.32*(2*abs(sin(1350-a_p2))-1)+0.16*sin(2430+a_p3))+a_crm*sin(7560); d42=w42+a_cuf; xo42=-0.786*(a_hw-a_cr); yo42=a_hd+0.237*a_bel+d42; xi42=-0.786*(a_hwi-a_cri); yi42=a_hdi+0.237*a_bel+d42;
    w43=a_crk*0.35*(0.52*(1-2*abs(sin(829.3+a_p1)))+0.32*(2*abs(sin(1382.1-a_p2))-1)+0.16*sin(2487.9+a_p3))+a_crm*sin(7740); d43=w43+a_cuf; xo43=-0.929*(a_hw-a_cr); yo43=a_hd+0.051*a_bel+d43; xi43=-0.929*(a_hwi-a_cri); yi43=a_hdi+0.051*a_bel+d43;
    w44=a_crk*0.18*(0.52*(1-2*abs(sin(848.6+a_p1)))+0.32*(2*abs(sin(1414.3-a_p2))-1)+0.16*sin(2545.7+a_p3))+a_crm*sin(7920); d44=w44+a_cuf; xo44=-a_hw+(0.625)*a_cr+(-0.375)*d44; yo44=a_hd+(-0.073)*a_cr+(0.927)*d44; xi44=-a_hwi+(0.625)*a_cri+(-0.375)*d44; yi44=a_hdi+(-0.073)*a_cri+(0.927)*d44;
    w45=a_crk*0.18*(0.52*(1-2*abs(sin(867.9+a_p1)))+0.32*(2*abs(sin(1446.4-a_p2))-1)+0.16*sin(2603.6+a_p3))+a_crm*sin(8100); d45=w45+a_cuf; xo45=-a_hw+(0.073)*a_cr+(-0.927)*d45; yo45=a_hd+(-0.625)*a_cr+(0.375)*d45; xi45=-a_hwi+(0.073)*a_cri+(-0.927)*d45; yi45=a_hdi+(-0.625)*a_cri+(0.375)*d45;
    w46=a_crk*0.3*(0.52*(1-2*abs(sin(887.1+a_p1)))+0.32*(2*abs(sin(1478.6-a_p2))-1)+0.16*sin(2661.4+a_p3))+a_crm*sin(8280); d46=w46+a_cuf; xo46=-a_hw+(0)*a_gin-d46; yo46=0.9*a_hd+(-0.828)*a_cr; xi46=-a_hwi+(0)*a_gin+0*a_gcomp-d46; yi46=0.9*a_hdi+(-0.828)*a_cri;
    w47=a_crk*0.42*(0.52*(1-2*abs(sin(906.4+a_p1)))+0.32*(2*abs(sin(1510.7-a_p2))-1)+0.16*sin(2719.3+a_p3))+a_crm*sin(8460); d47=w47+a_cuf; xo47=-a_hw+(0.2045)*a_gin-d47; yo47=0.7*a_hd+(-0.644)*a_cr; xi47=-a_hwi+(0.2045)*a_gin+1*a_gcomp-d47; yi47=0.7*a_hd+(-0.644)*a_cr;
    w48=a_crk*0.53*(0.52*(1-2*abs(sin(925.7+a_p1)))+0.32*(2*abs(sin(1542.9-a_p2))-1)+0.16*sin(2777.1+a_p3))+a_crm*sin(8640); d48=w48+a_cuf; xo48=-a_hw+(0.4318)*a_gin-d48; yo48=0.5*a_hd+(-0.46)*a_cr; xi48=-a_hwi+(0.4318)*a_gin+1*a_gcomp-d48; yi48=0.5*a_hd+(-0.46)*a_cr;
    w49=a_crk*0.64*(0.52*(1-2*abs(sin(945+a_p1)))+0.32*(2*abs(sin(1575-a_p2))-1)+0.16*sin(2835+a_p3))+a_crm*sin(8820); d49=w49+a_cuf; xo49=-a_hw+(0.6591)*a_gin-d49; yo49=0.3*a_hd+(-0.276)*a_cr; xi49=-a_hwi+(0.6591)*a_gin+1*a_gcomp-d49; yi49=0.3*a_hd+(-0.276)*a_cr;
    w50=a_crk*0.75*(0.52*(1-2*abs(sin(964.3+a_p1)))+0.32*(2*abs(sin(1607.1-a_p2))-1)+0.16*sin(2892.9+a_p3))+a_crm*sin(9000); d50=w50+a_cuf; xo50=-a_hw+(0.8864)*a_gin-d50; yo50=0.1*a_hd+(-0.092)*a_cr; xi50=-a_hwi+(0.8864)*a_gin+1*a_gcomp-d50; yi50=0.1*a_hd+(-0.092)*a_cr;
    w51=a_crk*0.74*(0.52*(1-2*abs(sin(983.6+a_p1)))+0.32*(2*abs(sin(1639.3-a_p2))-1)+0.16*sin(2950.7+a_p3))+a_crm*sin(9180); d51=w51+a_cuf; xo51=-a_hw+(0.8864)*a_gin-d51; yo51=-0.1*a_hd+(0.092)*a_cr; xi51=-a_hwi+(0.8864)*a_gin+1*a_gcomp-d51; yi51=-0.1*a_hd+(0.092)*a_cr;
    w52=a_crk*0.64*(0.52*(1-2*abs(sin(1002.9+a_p1)))+0.32*(2*abs(sin(1671.4-a_p2))-1)+0.16*sin(3008.6+a_p3))+a_crm*sin(9360); d52=w52+a_cuf; xo52=-a_hw+(0.6591)*a_gin-d52; yo52=-0.3*a_hd+(0.276)*a_cr; xi52=-a_hwi+(0.6591)*a_gin+1*a_gcomp-d52; yi52=-0.3*a_hd+(0.276)*a_cr;
    w53=a_crk*0.53*(0.52*(1-2*abs(sin(1022.1+a_p1)))+0.32*(2*abs(sin(1703.6-a_p2))-1)+0.16*sin(3066.4+a_p3))+a_crm*sin(9540); d53=w53+a_cuf; xo53=-a_hw+(0.4318)*a_gin-d53; yo53=-0.5*a_hd+(0.46)*a_cr; xi53=-a_hwi+(0.4318)*a_gin+1*a_gcomp-d53; yi53=-0.5*a_hd+(0.46)*a_cr;
    w54=a_crk*0.42*(0.52*(1-2*abs(sin(1041.4+a_p1)))+0.32*(2*abs(sin(1735.7-a_p2))-1)+0.16*sin(3124.3+a_p3))+a_crm*sin(9720); d54=w54+a_cuf; xo54=-a_hw+(0.2045)*a_gin-d54; yo54=-0.7*a_hd+(0.644)*a_cr; xi54=-a_hwi+(0.2045)*a_gin+1*a_gcomp-d54; yi54=-0.7*a_hd+(0.644)*a_cr;
    w55=a_crk*0.31*(0.52*(1-2*abs(sin(1060.7+a_p1)))+0.32*(2*abs(sin(1767.9-a_p2))-1)+0.16*sin(3182.1+a_p3))+a_crm*sin(9900); d55=w55+a_cuf; xo55=-a_hw+(0)*a_gin-d55; yo55=-0.9*a_hd+(0.828)*a_cr; xi55=-a_hwi+(0)*a_gin+0*a_gcomp-d55; yi55=-0.9*a_hdi+(0.828)*a_cri;
    ro = [
      [xo0*a_tc-(yo0)*a_ts+a_sx,xo0*a_ts+(yo0)*a_tc+a_sy,a_zo], [xo1*a_tc-(yo1)*a_ts+a_sx,xo1*a_ts+(yo1)*a_tc+a_sy,a_zo],
      [xo2*a_tc-(yo2)*a_ts+a_sx,xo2*a_ts+(yo2)*a_tc+a_sy,a_zo], [xo3*a_tc-(yo3)*a_ts+a_sx,xo3*a_ts+(yo3)*a_tc+a_sy,a_zo],
      [xo4*a_tc-(yo4)*a_ts+a_sx,xo4*a_ts+(yo4)*a_tc+a_sy,a_zo], [xo5*a_tc-(yo5)*a_ts+a_sx,xo5*a_ts+(yo5)*a_tc+a_sy,a_zo],
      [xo6*a_tc-(yo6)*a_ts+a_sx,xo6*a_ts+(yo6)*a_tc+a_sy,a_zo], [xo7*a_tc-(yo7)*a_ts+a_sx,xo7*a_ts+(yo7)*a_tc+a_sy,a_zo],
      [xo8*a_tc-(yo8)*a_ts+a_sx,xo8*a_ts+(yo8)*a_tc+a_sy,a_zo], [xo9*a_tc-(yo9)*a_ts+a_sx,xo9*a_ts+(yo9)*a_tc+a_sy,a_zo],
      [xo10*a_tc-(yo10)*a_ts+a_sx,xo10*a_ts+(yo10)*a_tc+a_sy,a_zo], [xo11*a_tc-(yo11)*a_ts+a_sx,xo11*a_ts+(yo11)*a_tc+a_sy,a_zo],
      [xo12*a_tc-(yo12)*a_ts+a_sx,xo12*a_ts+(yo12)*a_tc+a_sy,a_zo], [xo13*a_tc-(yo13)*a_ts+a_sx,xo13*a_ts+(yo13)*a_tc+a_sy,a_zo],
      [xo14*a_tc-(yo14)*a_ts+a_sx,xo14*a_ts+(yo14)*a_tc+a_sy,a_zo], [xo15*a_tc-(yo15)*a_ts+a_sx,xo15*a_ts+(yo15)*a_tc+a_sy,a_zo],
      [xo16*a_tc-(yo16)*a_ts+a_sx,xo16*a_ts+(yo16)*a_tc+a_sy,a_zo], [xo17*a_tc-(yo17)*a_ts+a_sx,xo17*a_ts+(yo17)*a_tc+a_sy,a_zo],
      [xo18*a_tc-(yo18)*a_ts+a_sx,xo18*a_ts+(yo18)*a_tc+a_sy,a_zo], [xo19*a_tc-(yo19)*a_ts+a_sx,xo19*a_ts+(yo19)*a_tc+a_sy,a_zo],
      [xo20*a_tc-(yo20)*a_ts+a_sx,xo20*a_ts+(yo20)*a_tc+a_sy,a_zo], [xo21*a_tc-(yo21)*a_ts+a_sx,xo21*a_ts+(yo21)*a_tc+a_sy,a_zo],
      [xo22*a_tc-(yo22)*a_ts+a_sx,xo22*a_ts+(yo22)*a_tc+a_sy,a_zo], [xo23*a_tc-(yo23)*a_ts+a_sx,xo23*a_ts+(yo23)*a_tc+a_sy,a_zo],
      [xo24*a_tc-(yo24)*a_ts+a_sx,xo24*a_ts+(yo24)*a_tc+a_sy,a_zo], [xo25*a_tc-(yo25)*a_ts+a_sx,xo25*a_ts+(yo25)*a_tc+a_sy,a_zo],
      [xo26*a_tc-(yo26)*a_ts+a_sx,xo26*a_ts+(yo26)*a_tc+a_sy,a_zo], [xo27*a_tc-(yo27)*a_ts+a_sx,xo27*a_ts+(yo27)*a_tc+a_sy,a_zo],
      [xo28*a_tc-(yo28)*a_ts+a_sx,xo28*a_ts+(yo28)*a_tc+a_sy,a_zo], [xo29*a_tc-(yo29)*a_ts+a_sx,xo29*a_ts+(yo29)*a_tc+a_sy,a_zo],
      [xo30*a_tc-(yo30)*a_ts+a_sx,xo30*a_ts+(yo30)*a_tc+a_sy,a_zo], [xo31*a_tc-(yo31)*a_ts+a_sx,xo31*a_ts+(yo31)*a_tc+a_sy,a_zo],
      [xo32*a_tc-(yo32)*a_ts+a_sx,xo32*a_ts+(yo32)*a_tc+a_sy,a_zo], [xo33*a_tc-(yo33)*a_ts+a_sx,xo33*a_ts+(yo33)*a_tc+a_sy,a_zo],
      [xo34*a_tc-(yo34)*a_ts+a_sx,xo34*a_ts+(yo34)*a_tc+a_sy,a_zo], [xo35*a_tc-(yo35)*a_ts+a_sx,xo35*a_ts+(yo35)*a_tc+a_sy,a_zo],
      [xo36*a_tc-(yo36)*a_ts+a_sx,xo36*a_ts+(yo36)*a_tc+a_sy,a_zo], [xo37*a_tc-(yo37)*a_ts+a_sx,xo37*a_ts+(yo37)*a_tc+a_sy,a_zo],
      [xo38*a_tc-(yo38)*a_ts+a_sx,xo38*a_ts+(yo38)*a_tc+a_sy,a_zo], [xo39*a_tc-(yo39)*a_ts+a_sx,xo39*a_ts+(yo39)*a_tc+a_sy,a_zo],
      [xo40*a_tc-(yo40)*a_ts+a_sx,xo40*a_ts+(yo40)*a_tc+a_sy,a_zo], [xo41*a_tc-(yo41)*a_ts+a_sx,xo41*a_ts+(yo41)*a_tc+a_sy,a_zo],
      [xo42*a_tc-(yo42)*a_ts+a_sx,xo42*a_ts+(yo42)*a_tc+a_sy,a_zo], [xo43*a_tc-(yo43)*a_ts+a_sx,xo43*a_ts+(yo43)*a_tc+a_sy,a_zo],
      [xo44*a_tc-(yo44)*a_ts+a_sx,xo44*a_ts+(yo44)*a_tc+a_sy,a_zo], [xo45*a_tc-(yo45)*a_ts+a_sx,xo45*a_ts+(yo45)*a_tc+a_sy,a_zo],
      [xo46*a_tc-(yo46)*a_ts+a_sx,xo46*a_ts+(yo46)*a_tc+a_sy,a_zo], [xo47*a_tc-(yo47)*a_ts+a_sx,xo47*a_ts+(yo47)*a_tc+a_sy,a_zo],
      [xo48*a_tc-(yo48)*a_ts+a_sx,xo48*a_ts+(yo48)*a_tc+a_sy,a_zo], [xo49*a_tc-(yo49)*a_ts+a_sx,xo49*a_ts+(yo49)*a_tc+a_sy,a_zo],
      [xo50*a_tc-(yo50)*a_ts+a_sx,xo50*a_ts+(yo50)*a_tc+a_sy,a_zo], [xo51*a_tc-(yo51)*a_ts+a_sx,xo51*a_ts+(yo51)*a_tc+a_sy,a_zo],
      [xo52*a_tc-(yo52)*a_ts+a_sx,xo52*a_ts+(yo52)*a_tc+a_sy,a_zo], [xo53*a_tc-(yo53)*a_ts+a_sx,xo53*a_ts+(yo53)*a_tc+a_sy,a_zo],
      [xo54*a_tc-(yo54)*a_ts+a_sx,xo54*a_ts+(yo54)*a_tc+a_sy,a_zo], [xo55*a_tc-(yo55)*a_ts+a_sx,xo55*a_ts+(yo55)*a_tc+a_sy,a_zo]
    ];
    ri = vase_solid_stl ? [] : [
      [xi0*a_tc-(yi0)*a_ts+a_sx,xi0*a_ts+(yi0)*a_tc+a_sy,a_zi], [xi1*a_tc-(yi1)*a_ts+a_sx,xi1*a_ts+(yi1)*a_tc+a_sy,a_zi],
      [xi2*a_tc-(yi2)*a_ts+a_sx,xi2*a_ts+(yi2)*a_tc+a_sy,a_zi], [xi3*a_tc-(yi3)*a_ts+a_sx,xi3*a_ts+(yi3)*a_tc+a_sy,a_zi],
      [xi4*a_tc-(yi4)*a_ts+a_sx,xi4*a_ts+(yi4)*a_tc+a_sy,a_zi], [xi5*a_tc-(yi5)*a_ts+a_sx,xi5*a_ts+(yi5)*a_tc+a_sy,a_zi],
      [xi6*a_tc-(yi6)*a_ts+a_sx,xi6*a_ts+(yi6)*a_tc+a_sy,a_zi], [xi7*a_tc-(yi7)*a_ts+a_sx,xi7*a_ts+(yi7)*a_tc+a_sy,a_zi],
      [xi8*a_tc-(yi8)*a_ts+a_sx,xi8*a_ts+(yi8)*a_tc+a_sy,a_zi], [xi9*a_tc-(yi9)*a_ts+a_sx,xi9*a_ts+(yi9)*a_tc+a_sy,a_zi],
      [xi10*a_tc-(yi10)*a_ts+a_sx,xi10*a_ts+(yi10)*a_tc+a_sy,a_zi], [xi11*a_tc-(yi11)*a_ts+a_sx,xi11*a_ts+(yi11)*a_tc+a_sy,a_zi],
      [xi12*a_tc-(yi12)*a_ts+a_sx,xi12*a_ts+(yi12)*a_tc+a_sy,a_zi], [xi13*a_tc-(yi13)*a_ts+a_sx,xi13*a_ts+(yi13)*a_tc+a_sy,a_zi],
      [xi14*a_tc-(yi14)*a_ts+a_sx,xi14*a_ts+(yi14)*a_tc+a_sy,a_zi], [xi15*a_tc-(yi15)*a_ts+a_sx,xi15*a_ts+(yi15)*a_tc+a_sy,a_zi],
      [xi16*a_tc-(yi16)*a_ts+a_sx,xi16*a_ts+(yi16)*a_tc+a_sy,a_zi], [xi17*a_tc-(yi17)*a_ts+a_sx,xi17*a_ts+(yi17)*a_tc+a_sy,a_zi],
      [xi18*a_tc-(yi18)*a_ts+a_sx,xi18*a_ts+(yi18)*a_tc+a_sy,a_zi], [xi19*a_tc-(yi19)*a_ts+a_sx,xi19*a_ts+(yi19)*a_tc+a_sy,a_zi],
      [xi20*a_tc-(yi20)*a_ts+a_sx,xi20*a_ts+(yi20)*a_tc+a_sy,a_zi], [xi21*a_tc-(yi21)*a_ts+a_sx,xi21*a_ts+(yi21)*a_tc+a_sy,a_zi],
      [xi22*a_tc-(yi22)*a_ts+a_sx,xi22*a_ts+(yi22)*a_tc+a_sy,a_zi], [xi23*a_tc-(yi23)*a_ts+a_sx,xi23*a_ts+(yi23)*a_tc+a_sy,a_zi],
      [xi24*a_tc-(yi24)*a_ts+a_sx,xi24*a_ts+(yi24)*a_tc+a_sy,a_zi], [xi25*a_tc-(yi25)*a_ts+a_sx,xi25*a_ts+(yi25)*a_tc+a_sy,a_zi],
      [xi26*a_tc-(yi26)*a_ts+a_sx,xi26*a_ts+(yi26)*a_tc+a_sy,a_zi], [xi27*a_tc-(yi27)*a_ts+a_sx,xi27*a_ts+(yi27)*a_tc+a_sy,a_zi],
      [xi28*a_tc-(yi28)*a_ts+a_sx,xi28*a_ts+(yi28)*a_tc+a_sy,a_zi], [xi29*a_tc-(yi29)*a_ts+a_sx,xi29*a_ts+(yi29)*a_tc+a_sy,a_zi],
      [xi30*a_tc-(yi30)*a_ts+a_sx,xi30*a_ts+(yi30)*a_tc+a_sy,a_zi], [xi31*a_tc-(yi31)*a_ts+a_sx,xi31*a_ts+(yi31)*a_tc+a_sy,a_zi],
      [xi32*a_tc-(yi32)*a_ts+a_sx,xi32*a_ts+(yi32)*a_tc+a_sy,a_zi], [xi33*a_tc-(yi33)*a_ts+a_sx,xi33*a_ts+(yi33)*a_tc+a_sy,a_zi],
      [xi34*a_tc-(yi34)*a_ts+a_sx,xi34*a_ts+(yi34)*a_tc+a_sy,a_zi], [xi35*a_tc-(yi35)*a_ts+a_sx,xi35*a_ts+(yi35)*a_tc+a_sy,a_zi],
      [xi36*a_tc-(yi36)*a_ts+a_sx,xi36*a_ts+(yi36)*a_tc+a_sy,a_zi], [xi37*a_tc-(yi37)*a_ts+a_sx,xi37*a_ts+(yi37)*a_tc+a_sy,a_zi],
      [xi38*a_tc-(yi38)*a_ts+a_sx,xi38*a_ts+(yi38)*a_tc+a_sy,a_zi], [xi39*a_tc-(yi39)*a_ts+a_sx,xi39*a_ts+(yi39)*a_tc+a_sy,a_zi],
      [xi40*a_tc-(yi40)*a_ts+a_sx,xi40*a_ts+(yi40)*a_tc+a_sy,a_zi], [xi41*a_tc-(yi41)*a_ts+a_sx,xi41*a_ts+(yi41)*a_tc+a_sy,a_zi],
      [xi42*a_tc-(yi42)*a_ts+a_sx,xi42*a_ts+(yi42)*a_tc+a_sy,a_zi], [xi43*a_tc-(yi43)*a_ts+a_sx,xi43*a_ts+(yi43)*a_tc+a_sy,a_zi],
      [xi44*a_tc-(yi44)*a_ts+a_sx,xi44*a_ts+(yi44)*a_tc+a_sy,a_zi], [xi45*a_tc-(yi45)*a_ts+a_sx,xi45*a_ts+(yi45)*a_tc+a_sy,a_zi],
      [xi46*a_tc-(yi46)*a_ts+a_sx,xi46*a_ts+(yi46)*a_tc+a_sy,a_zi], [xi47*a_tc-(yi47)*a_ts+a_sx,xi47*a_ts+(yi47)*a_tc+a_sy,a_zi],
      [xi48*a_tc-(yi48)*a_ts+a_sx,xi48*a_ts+(yi48)*a_tc+a_sy,a_zi], [xi49*a_tc-(yi49)*a_ts+a_sx,xi49*a_ts+(yi49)*a_tc+a_sy,a_zi],
      [xi50*a_tc-(yi50)*a_ts+a_sx,xi50*a_ts+(yi50)*a_tc+a_sy,a_zi], [xi51*a_tc-(yi51)*a_ts+a_sx,xi51*a_ts+(yi51)*a_tc+a_sy,a_zi],
      [xi52*a_tc-(yi52)*a_ts+a_sx,xi52*a_ts+(yi52)*a_tc+a_sy,a_zi], [xi53*a_tc-(yi53)*a_ts+a_sx,xi53*a_ts+(yi53)*a_tc+a_sy,a_zi],
      [xi54*a_tc-(yi54)*a_ts+a_sx,xi54*a_ts+(yi54)*a_tc+a_sy,a_zi], [xi55*a_tc-(yi55)*a_ts+a_sx,xi55*a_ts+(yi55)*a_tc+a_sy,a_zi]
    ];
    b0 = iz * 56;
    b1 = (iz + 1) * 56;
    in_off = (n_z + 1) * 56;
    ib0 = in_off + b0;
    ib1 = in_off + b1;
    bo = (iz == n_z) ? [] : [[b0+0,b1+0,b1+1],[b0+0,b1+1,b0+1],[b0+1,b1+1,b1+2],[b0+1,b1+2,b0+2],[b0+2,b1+2,b1+3],[b0+2,b1+3,b0+3],[b0+3,b1+3,b1+4],[b0+3,b1+4,b0+4],[b0+4,b1+4,b1+5],[b0+4,b1+5,b0+5],[b0+5,b1+5,b1+6],[b0+5,b1+6,b0+6],[b0+6,b1+6,b1+7],[b0+6,b1+7,b0+7],[b0+7,b1+7,b1+8],[b0+7,b1+8,b0+8],[b0+8,b1+8,b1+9],[b0+8,b1+9,b0+9],[b0+9,b1+9,b1+10],[b0+9,b1+10,b0+10],[b0+10,b1+10,b1+11],[b0+10,b1+11,b0+11],[b0+11,b1+11,b1+12],[b0+11,b1+12,b0+12],[b0+12,b1+12,b1+13],[b0+12,b1+13,b0+13],[b0+13,b1+13,b1+14],[b0+13,b1+14,b0+14],[b0+14,b1+14,b1+15],[b0+14,b1+15,b0+15],[b0+15,b1+15,b1+16],[b0+15,b1+16,b0+16],[b0+16,b1+16,b1+17],[b0+16,b1+17,b0+17],[b0+17,b1+17,b1+18],[b0+17,b1+18,b0+18],[b0+18,b1+18,b1+19],[b0+18,b1+19,b0+19],[b0+19,b1+19,b1+20],[b0+19,b1+20,b0+20],[b0+20,b1+20,b1+21],[b0+20,b1+21,b0+21],[b0+21,b1+21,b1+22],[b0+21,b1+22,b0+22],[b0+22,b1+22,b1+23],[b0+22,b1+23,b0+23],[b0+23,b1+23,b1+24],[b0+23,b1+24,b0+24],[b0+24,b1+24,b1+25],[b0+24,b1+25,b0+25],[b0+25,b1+25,b1+26],[b0+25,b1+26,b0+26],[b0+26,b1+26,b1+27],[b0+26,b1+27,b0+27],[b0+27,b1+27,b1+28],[b0+27,b1+28,b0+28],[b0+28,b1+28,b1+29],[b0+28,b1+29,b0+29],[b0+29,b1+29,b1+30],[b0+29,b1+30,b0+30],[b0+30,b1+30,b1+31],[b0+30,b1+31,b0+31],[b0+31,b1+31,b1+32],[b0+31,b1+32,b0+32],[b0+32,b1+32,b1+33],[b0+32,b1+33,b0+33],[b0+33,b1+33,b1+34],[b0+33,b1+34,b0+34],[b0+34,b1+34,b1+35],[b0+34,b1+35,b0+35],[b0+35,b1+35,b1+36],[b0+35,b1+36,b0+36],[b0+36,b1+36,b1+37],[b0+36,b1+37,b0+37],[b0+37,b1+37,b1+38],[b0+37,b1+38,b0+38],[b0+38,b1+38,b1+39],[b0+38,b1+39,b0+39],[b0+39,b1+39,b1+40],[b0+39,b1+40,b0+40],[b0+40,b1+40,b1+41],[b0+40,b1+41,b0+41],[b0+41,b1+41,b1+42],[b0+41,b1+42,b0+42],[b0+42,b1+42,b1+43],[b0+42,b1+43,b0+43],[b0+43,b1+43,b1+44],[b0+43,b1+44,b0+44],[b0+44,b1+44,b1+45],[b0+44,b1+45,b0+45],[b0+45,b1+45,b1+46],[b0+45,b1+46,b0+46],[b0+46,b1+46,b1+47],[b0+46,b1+47,b0+47],[b0+47,b1+47,b1+48],[b0+47,b1+48,b0+48],[b0+48,b1+48,b1+49],[b0+48,b1+49,b0+49],[b0+49,b1+49,b1+50],[b0+49,b1+50,b0+50],[b0+50,b1+50,b1+51],[b0+50,b1+51,b0+51],[b0+51,b1+51,b1+52],[b0+51,b1+52,b0+52],[b0+52,b1+52,b1+53],[b0+52,b1+53,b0+53],[b0+53,b1+53,b1+54],[b0+53,b1+54,b0+54],[b0+54,b1+54,b1+55],[b0+54,b1+55,b0+55],[b0+55,b1+55,b1+0],[b0+55,b1+0,b0+0]];
    bi = (vase_solid_stl || iz == n_z) ? [] : [[ib0+0,ib1+1,ib1+0],[ib0+0,ib0+1,ib1+1],[ib0+1,ib1+2,ib1+1],[ib0+1,ib0+2,ib1+2],[ib0+2,ib1+3,ib1+2],[ib0+2,ib0+3,ib1+3],[ib0+3,ib1+4,ib1+3],[ib0+3,ib0+4,ib1+4],[ib0+4,ib1+5,ib1+4],[ib0+4,ib0+5,ib1+5],[ib0+5,ib1+6,ib1+5],[ib0+5,ib0+6,ib1+6],[ib0+6,ib1+7,ib1+6],[ib0+6,ib0+7,ib1+7],[ib0+7,ib1+8,ib1+7],[ib0+7,ib0+8,ib1+8],[ib0+8,ib1+9,ib1+8],[ib0+8,ib0+9,ib1+9],[ib0+9,ib1+10,ib1+9],[ib0+9,ib0+10,ib1+10],[ib0+10,ib1+11,ib1+10],[ib0+10,ib0+11,ib1+11],[ib0+11,ib1+12,ib1+11],[ib0+11,ib0+12,ib1+12],[ib0+12,ib1+13,ib1+12],[ib0+12,ib0+13,ib1+13],[ib0+13,ib1+14,ib1+13],[ib0+13,ib0+14,ib1+14],[ib0+14,ib1+15,ib1+14],[ib0+14,ib0+15,ib1+15],[ib0+15,ib1+16,ib1+15],[ib0+15,ib0+16,ib1+16],[ib0+16,ib1+17,ib1+16],[ib0+16,ib0+17,ib1+17],[ib0+17,ib1+18,ib1+17],[ib0+17,ib0+18,ib1+18],[ib0+18,ib1+19,ib1+18],[ib0+18,ib0+19,ib1+19],[ib0+19,ib1+20,ib1+19],[ib0+19,ib0+20,ib1+20],[ib0+20,ib1+21,ib1+20],[ib0+20,ib0+21,ib1+21],[ib0+21,ib1+22,ib1+21],[ib0+21,ib0+22,ib1+22],[ib0+22,ib1+23,ib1+22],[ib0+22,ib0+23,ib1+23],[ib0+23,ib1+24,ib1+23],[ib0+23,ib0+24,ib1+24],[ib0+24,ib1+25,ib1+24],[ib0+24,ib0+25,ib1+25],[ib0+25,ib1+26,ib1+25],[ib0+25,ib0+26,ib1+26],[ib0+26,ib1+27,ib1+26],[ib0+26,ib0+27,ib1+27],[ib0+27,ib1+28,ib1+27],[ib0+27,ib0+28,ib1+28],[ib0+28,ib1+29,ib1+28],[ib0+28,ib0+29,ib1+29],[ib0+29,ib1+30,ib1+29],[ib0+29,ib0+30,ib1+30],[ib0+30,ib1+31,ib1+30],[ib0+30,ib0+31,ib1+31],[ib0+31,ib1+32,ib1+31],[ib0+31,ib0+32,ib1+32],[ib0+32,ib1+33,ib1+32],[ib0+32,ib0+33,ib1+33],[ib0+33,ib1+34,ib1+33],[ib0+33,ib0+34,ib1+34],[ib0+34,ib1+35,ib1+34],[ib0+34,ib0+35,ib1+35],[ib0+35,ib1+36,ib1+35],[ib0+35,ib0+36,ib1+36],[ib0+36,ib1+37,ib1+36],[ib0+36,ib0+37,ib1+37],[ib0+37,ib1+38,ib1+37],[ib0+37,ib0+38,ib1+38],[ib0+38,ib1+39,ib1+38],[ib0+38,ib0+39,ib1+39],[ib0+39,ib1+40,ib1+39],[ib0+39,ib0+40,ib1+40],[ib0+40,ib1+41,ib1+40],[ib0+40,ib0+41,ib1+41],[ib0+41,ib1+42,ib1+41],[ib0+41,ib0+42,ib1+42],[ib0+42,ib1+43,ib1+42],[ib0+42,ib0+43,ib1+43],[ib0+43,ib1+44,ib1+43],[ib0+43,ib0+44,ib1+44],[ib0+44,ib1+45,ib1+44],[ib0+44,ib0+45,ib1+45],[ib0+45,ib1+46,ib1+45],[ib0+45,ib0+46,ib1+46],[ib0+46,ib1+47,ib1+46],[ib0+46,ib0+47,ib1+47],[ib0+47,ib1+48,ib1+47],[ib0+47,ib0+48,ib1+48],[ib0+48,ib1+49,ib1+48],[ib0+48,ib0+49,ib1+49],[ib0+49,ib1+50,ib1+49],[ib0+49,ib0+50,ib1+50],[ib0+50,ib1+51,ib1+50],[ib0+50,ib0+51,ib1+51],[ib0+51,ib1+52,ib1+51],[ib0+51,ib0+52,ib1+52],[ib0+52,ib1+53,ib1+52],[ib0+52,ib0+53,ib1+53],[ib0+53,ib1+54,ib1+53],[ib0+53,ib0+54,ib1+54],[ib0+54,ib1+55,ib1+54],[ib0+54,ib0+55,ib1+55],[ib0+55,ib1+0,ib1+55],[ib0+55,ib0+0,ib1+0]];
    n_gpo = concat(gpo, ro);
    n_gpi = vase_solid_stl ? [] : concat(gpi, ri);
    n_gfo = concat(gfo, bo);
    n_gfi = vase_solid_stl ? [] : concat(gfi, bi);
    flush = (sub == 9);
    paper_bag_vase(
      iz + 1,
      flush ? 0 : sub + 1,
      flush ? [] : n_gpo,
      flush ? [] : n_gpi,
      flush ? [] : n_gfo,
      flush ? [] : n_gfi,
      flush ? concat(po_g, [n_gpo]) : po_g,
      (vase_solid_stl || !flush) ? pi_g : concat(pi_g, [n_gpi]),
      flush ? concat(fo_g, [n_gfo]) : fo_g,
      (vase_solid_stl || !flush) ? fi_g : concat(fi_g, [n_gfi])
    );
  }
}

paper_bag_vase(0, 0, [], [], [], [], [], [], [], []);
