// @rush/1
// Параметрическое крепление SKADIS для коробки (по ikea_skadis_scissors.3mf)
segments 48
param thickness = 4.8mm range 3mm..8mm
param stem_w = 10mm range 6mm..16mm
param stem_h = 3.5mm range 2mm..6mm
param neck_w = 5mm range 3mm..8mm
param neck_h = 7.5mm range 5mm..12mm
param wing_w = 14.6mm range 10mm..20mm
param bar_w = 26.9mm range 18mm..34mm
param bar_h = 3mm range 2mm..5mm
param slit = 1mm range 0mm..2mm
param tol = 0mm range -0.3mm..0.3mm

y0 = 0mm - stem_h - neck_h / 2
y1 = y0 + stem_h
y2 = y1 + neck_h
y3 = y2 + 3mm
y4 = y3 + bar_h
profile = polygon([[0mm - stem_w / 2, y0], [stem_w / 2, y0], [stem_w / 2, y1], [neck_w / 2, y1], [neck_w / 2, y2], [wing_w / 2, y2], [bar_w / 2 - 2.6mm, y3], [bar_w / 2, y3], [bar_w / 2, y4], [0mm - bar_w / 2, y4], [0mm - bar_w / 2, y3], [0mm - bar_w / 2 + 2.6mm, y3], [0mm - wing_w / 2, y2], [0mm - neck_w / 2, y2], [0mm - neck_w / 2, y1], [0mm - stem_w / 2, y1]]).offset(delta: tol)
body = profile.extrude(thickness)
cut = box(slit, neck_h + stem_h, thickness + 2mm).move(0mm - slit / 2, y0 - 1mm, -1mm)
clip = slit > 0mm ? body.subtract(cut) : body
show clip
