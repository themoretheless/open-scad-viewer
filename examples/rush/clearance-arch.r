// @rush/1
// Move over a fixed obstacle on a rational arch. Set the middle weight
// to 0.001 to bring the boxes too close at parameter 2.5.
obstacle = brep_box([0,0,0],[1mm,1mm,1mm])
slider = brep_box([-4mm,0,0],[-3mm,1mm,1mm])
path = nurbs_curve(degree:2,knots:[-2,-2,-2,7,7,7],control_points:[[0,0,0],[4mm,8mm,0],[8mm,0,0]],weights:[1,0.75,1])
arrived = slider.brep_move_with_clearance(obstacle,path,minimum_mm:0.9mm)
result = brep_assemble_solids(obstacle,arrived,minimum_mm:0.9mm)
show result.brep_tessellate(4)
