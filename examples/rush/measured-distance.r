// @rush/1
// A ball beside a plate with a hole. The hole is trimmed away, so the nearest
// material is its rim, not the plane of the plate under the ball.
plate = brep_box([-10mm,-10mm,-2mm],[10mm,10mm,0mm]).brep_subtract(brep_cylinder(radius:4mm,height:6mm).transform([[1,0,0,0],[0,1,0,0],[0,0,1,-4mm],[0,0,0,1]]))
ball = brep_sphere(radius:1mm).transform([[1,0,0,1mm],[0,1,0,0],[0,0,1,4mm],[0,0,0,1]])
measured = plate.brep_measure_distance(ball,tolerance_mm:0.01mm)
show measured.brep_tessellate(16)
