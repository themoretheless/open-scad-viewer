// @rush/1
// Counterbore on a saddle. Here x=8u and y=8v, so a UV radius of 0.125 gives 1 mm in plan.
// Through radius 1 mm, seat radius 2 mm, depth 1 mm along Z. Volume (192 - 6*pi) mm^3.
base = bezier_surface(points:[[[0,0,0],[0,4,0],[0,8,0]],[[4,0,0],[4,4,0.0625],[4,8,0.125]],[[8,0,0],[8,4,0.125],[8,8,0.25]]])
roof = bezier_surface(points:[[[0,0,3],[0,4,3],[0,8,3]],[[4,0,3],[4,4,3.0625],[4,8,3.125]],[[8,0,3],[8,4,3.125],[8,8,3.25]]])
stock = base.brep_ruled_solid(roof)
ledge = bezier_surface(points:[[[0,0,2],[0,4,2],[0,8,2]],[[4,0,2],[4,4,2.0625],[4,8,2.125]],[[8,0,2],[8,4,2.125],[8,8,2.25]]])
layer = ledge.brep_ruled_between(roof)
seat = layer.brep_ruled_trim(roof,center:[0.5,0.5],axis_u:[0.25,0],axis_v:[0,0.25])
recessed = stock.brep_ruled_subtract(seat)
part = recessed.brep_ruled_punch(roof,center:[0.5,0.5],axis_u:[0.125,0],axis_v:[0,0.125])
show part.brep_tessellate(12)
