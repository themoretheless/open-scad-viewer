// @rush/1
// A round pocket in a saddle. The common UV circle has radius 1/4.
// The removable lens has volume pi / 8 mm^3 and just two trimmed faces.
base = bezier_surface(points:[[[0,0,0],[0,4,0],[0,8,0]],[[4,0,0],[4,4,0.0625],[4,8,0.125]],[[8,0,0],[8,4,0.125],[8,8,0.25]]])
roof = bezier_surface(points:[[[0,0,3],[0,4,3],[0,8,3]],[[4,0,3],[4,4,3.0625],[4,8,3.125]],[[8,0,3],[8,4,3.125],[8,8,3.25]]])
tool = bezier_surface(points:[[[0,0,3.4375],[0,4,2.9375],[0,8,3.4375]],[[4,0,2.9375],[4,4,2.5],[4,8,3.0625]],[[8,0,3.4375],[8,4,3.0625],[8,8,3.6875]]])
stock = base.brep_ruled_solid(roof)
lens = roof.brep_ruled_between_below(tool)
pocket = stock.brep_ruled_subtract(lens)
show pocket.brep_tessellate(24)
