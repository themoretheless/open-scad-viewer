// @rush/1
// A shaft passes through a trimmed annular cap at each end of the sleeve.
// Nominal clearance 0.5 mm, minimum clearance after eccentricity 0.3 mm.
sleeve = brep_tube(outer_radius:2.5mm,inner_radius:1.5mm,height:8mm)
shaft = brep_cylinder(radius:1mm,height:12mm).transform([[1,0,0,0.2mm],[0,1,0,0],[0,0,1,-2mm],[0,0,0,1]])
pair = brep_assemble_solids(sleeve,shaft,minimum_mm:0.29mm)
show pair.brep_tessellate(24)
