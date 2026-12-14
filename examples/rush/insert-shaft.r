// @rush/1
// Insert the shaft by 12 mm while holding its orientation and eccentricity.
// The first path point is a reference, not an absolute placement.
sleeve = brep_tube(outer_radius:2.5mm,inner_radius:1.5mm,height:8mm)
shaft = brep_cylinder(radius:1mm,height:12mm).transform([[1,0,0,0.2mm],[0,1,0,0],[0,0,1,-14mm],[0,0,0,1]])
travel = nurbs_curve(degree:1,knots:[0,0,1,2,2],control_points:[[0,0,2mm],[0,0,8mm],[0,0,14mm]],weights:[1,1,1])
seated = shaft.brep_move_with_clearance(sleeve,travel,minimum_mm:0.29mm)
bearing = brep_assemble_solids(sleeve,seated,minimum_mm:0.29mm)
show bearing.brep_tessellate(24)
