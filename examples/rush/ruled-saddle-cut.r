// @rush/1
// Two curved roofs exchange order along a parabolic arc. Keep the higher one.
base = bezier_surface(points:[[[0,0,0],[0,4,0],[0,8,0]],[[4,0,0],[4,4,0.0625],[4,8,0.125]],[[8,0,0],[8,4,0.125],[8,8,0.25]]])
roof = bezier_surface(points:[[[0,0,3],[0,4,3],[0,8,3]],[[4,0,3],[4,4,3.0625],[4,8,3.125]],[[8,0,3],[8,4,3.125],[8,8,3.25]]])
tool = bezier_surface(points:[[[0,0,2.75],[0,4,3.25],[0,8,3.75]],[[4,0,2.25],[4,4,2.8125],[4,8,3.375]],[[8,0,2.75],[8,4,3.375],[8,8,4]]])
stock = base.brep_ruled_solid(roof)
other = base.brep_ruled_solid(tool)
cover = stock.brep_ruled_union(other)
show cover.brep_tessellate(14)
