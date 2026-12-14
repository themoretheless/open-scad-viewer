// @rush/1
base = bezier_surface(points:[[[0,0,0],[0,4,0],[0,8,0]],[[4,0,0],[4,4,0.0625],[4,8,0.125]],[[8,0,0],[8,4,0.125],[8,8,0.25]]])
roof = bezier_surface(points:[[[0,0,3],[0,4,3],[0,8,3]],[[4,0,3],[4,4,3.0625],[4,8,3.125]],[[8,0,3],[8,4,3.125],[8,8,3.25]]])
tool = bezier_surface(points:[[[0,0,2.75],[0,4,3.25],[0,8,3.75]],[[4,0,2.25],[4,4,2.8125],[4,8,3.375]],[[8,0,2.75],[8,4,3.375],[8,8,4]]])
stock = base.brep_ruled_solid(roof)
// Keep material on the negative side of the cutter. Try brep_ruled_above,
// brep_ruled_inside or brep_ruled_outside to see the other results.
piece = stock.brep_ruled_below(tool)
show piece.brep_tessellate(14)
