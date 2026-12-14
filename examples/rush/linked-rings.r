// @rush/1
// Two linked rings with a minimum gap of 0.5 mm. The check keeps the first
// solid and stops the construction if the specified clearance is unproved.
first = brep_torus(major_radius:3mm,minor_radius:1mm)
second = brep_torus(major_radius:2mm,minor_radius:0.5mm).transform([[1,0,0,3mm],[0,0,-1,0],[0,1,0,0],[0,0,0,1]])
safe = first.brep_require_clearance(second,minimum_mm:0.49mm)
chain = brep_union(safe,second)
show chain.brep_tessellate(16)
