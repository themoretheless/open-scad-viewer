// @rush/1
// Keep both outer skins of a curved laminate. All dimensions are in mm.
base = bezier_surface(points:[[[0,0,0],[0,8,0]],[[4,0,2],[4,8,1]],[[8,0,0],[8,8,1]]])
inner = bezier_surface(points:[[[0,0,1],[0,8,1]],[[4,0,3],[4,8,2]],[[8,0,1],[8,8,2]]])
outer = bezier_surface(points:[[[0,0,3],[0,8,3]],[[4,0,5],[4,8,4]],[[8,0,3],[8,8,4]]])
cap = bezier_surface(points:[[[0,0,4],[0,8,4]],[[4,0,6],[4,8,5]],[[8,0,4],[8,8,5]]])
stock = base.brep_ruled_solid(cap, tolerance_mm:0.000001mm)
core = inner.brep_ruled_solid(outer)
skins = stock.brep_ruled_subtract(core, max_cells:20000)
show skins.brep_tessellate(12)
