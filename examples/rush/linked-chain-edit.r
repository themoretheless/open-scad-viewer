// @rush/1
first = brep_torus(major_radius:3mm,minor_radius:0.5mm)
middle = first.transform([[1,0,0,4.5mm],[0,0,-1,0],[0,1,0,0],[0,0,0,1]])
last = first.transform([[1,0,0,9mm],[0,1,0,0],[0,0,1,0],[0,0,0,1]])
links = brep_assemble_solids(first,middle,last,minimum_mm:0.49mm)
// Remove and reinsert the centre link without changing either end.
ends = brep_subtract(links,middle)
restored = brep_union(ends,middle)
show restored.brep_tessellate(16)
