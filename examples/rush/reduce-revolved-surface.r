// @rush/1
// Quarter of a conical wall. The interior pole has a 0.00002 mm X deviation.
// The end arcs, axial endpoints and native UV intervals remain unchanged.
wall = bezier_surface(points:[[[3,0,0],[2,0,2.5],[1,0,5]],[[3,3,0],[2.00002,2,2.5],[1,1,5]],[[0,3,0],[0,2,2.5],[0,1,5]]],weights:[[1,1,1],[0.7071067811865476,0.7071067811865476,0.7071067811865476],[1,1,1]])
reduced = wall.surface_reduce_revolved(tolerance_mm:0.0001mm,analytic_tolerance_mm:0.0000001mm)
show reduced.tessellate(20,4)
