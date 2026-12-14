// @rush/1
// Rechart the annular bottom of a tube while retaining both trimmed loops.
// U on the result follows old V from 4 to 2. V follows old U from -2 to 6.
pipe = brep_tube(outer_radius:3mm,inner_radius:1.5mm,height:5mm)
journal = pipe.brep_history_start()
bottom = journal.brep_rechart_face(face:8,u_range:[4,2],v_range:[-2,6],transpose_axes:true)
show bottom.brep_tessellate(16)
