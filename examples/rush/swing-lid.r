// @rush/1
// A lid swings a quarter turn about a corner and passes a round post.
// Its far corner runs on a radius of 10.05 mm; the post begins at 10.81 mm.
// The proof uses the square of control points around the post, 10.61 mm away.
lid = brep_box([0,0,0],[10mm,1mm,5mm])
post = brep_cylinder(radius:0.5mm,height:5mm).transform([[1,0,0,8mm],[0,1,0,8mm],[0,0,1,0],[0,0,0,1]])
open = lid.brep_turn_with_clearance(post,axis:[0,0,1],angle_deg:90,minimum_mm:0.5mm)
show open.brep_tessellate(8)
