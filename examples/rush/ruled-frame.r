// @rush/1
// Saddle frame with a through window. Native UV on the top face.
// 6 mm outer width, 2 mm opening, 3 mm vertical thickness. Volume 96 mm^3.
base = bezier_surface(points:[[[0,0,0],[0,4,0],[0,8,0]],[[4,0,0],[4,4,0.0625],[4,8,0.125]],[[8,0,0],[8,4,0.125],[8,8,0.25]]])
roof = bezier_surface(points:[[[0,0,3],[0,4,3],[0,8,3]],[[4,0,3],[4,4,3.0625],[4,8,3.125]],[[8,0,3],[8,4,3.125],[8,8,3.25]]])
stock = base.brep_ruled_solid(roof)
frame = stock.brep_ruled_trim(roof,outer:[[0.125,0.125],[0.875,0.125],[0.875,0.875],[0.125,0.875]],holes:[[[0.375,0.375],[0.625,0.375],[0.625,0.625],[0.375,0.625]]])
show frame.brep_tessellate(12)
