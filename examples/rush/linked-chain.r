// @rush/1
// Three occurrences of the same ring. Adjacent links have 0.5 mm clearance.
// Moving the last centre to 9.25 mm violates the gap between links 2 and 3.
first = brep_torus(major_radius:3mm,minor_radius:0.5mm)
middle = first.transform([[1,0,0,4.5mm],[0,0,-1,0],[0,1,0,0],[0,0,0,1]])
last = first.transform([[1,0,0,9mm],[0,1,0,0],[0,0,1,0],[0,0,0,1]])
links = brep_assemble_solids(first,middle,last,minimum_mm:0.49mm)
show links.brep_tessellate(16)
