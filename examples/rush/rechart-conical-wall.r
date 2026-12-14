// @rush/1
// The same quarter of a frustum, transposed into an axial U direction.
// Its four boundary curves and the other five faces keep their identities.
blank = brep_frustum(bottom_radius:3mm,top_radius:1mm,height:5mm)
axial = bezier_surface(points:[[[3,0,0],[3,3,0],[0,3,0]],[[1,0,5],[1,1,5],[0,1,5]]],weights:[[1,0.7071067811865476,1],[1,0.7071067811865476,1]])
journal = blank.brep_history_start()
turned = journal.brep_replace_surface(face:0,target_geometry:axial)
show turned.brep_tessellate(16)
