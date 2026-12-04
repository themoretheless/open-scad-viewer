//! Legacy organizer box SCAD generator (`?generator=box` compatibility).

use super::js_num;
use super::skadis_schema::LegacyBoxParams;
use super::skadis_validation::parse_legacy_box_value;
use value_codec::Value;

const BOX_GEOMETRY_SOURCE: &str = r#"$fn = 12;
slope = tan(front_angle);
radius = corner_radius;
wall_height = height-floor;
inner_radius = max(0,radius-wall);
divider_margin=max(wall,radius);
divider_step=(width-2*divider_margin)/(dividers+1);
// Structural hook placement: align with internal dividers when hook_count == dividers,
// otherwise place outermost hooks at Airy/Bessel minimum-sag points (~0.2071 of straight rear span)
// so shear transfers into the stiff corner posts / side walls instead of bending the center span.
hook_span = width-2*radius;
hook_bessel_span = max(0, width-2*max(radius+hook_width/2, radius+0.2071*hook_span));
hook_step = hook_spacing>0 ? hook_spacing : (hook_count<=1 ? 0 : (dividers==hook_count ? divider_step : (hook_bessel_span>=(hook_count-1)*hook_width*1.15 ? hook_bessel_span/(hook_count-1) : hook_span/(hook_count+1))));
// Cut holes in flat profiles before extrusion to bound 3D Boolean work.
module outline(a,b,slope=0) { polygon([[0,0],[a,0],[a+b*slope,b],[0,b]]); }
// Upright FDM cells have two sloping roof edges and no clipped/rounded ceiling.
// Bound horizontal growth per vertical rise after front tilt and cylindrical stretch.
print_stretch = bend_radius>0 ? max(1,1+(bend_reverse ? 0 : depth+wall_height*max(0,slope))/bend_radius) : 1;
roof_ratio = sqrt(max(0,tan(overhang_angle)*tan(overhang_angle)-slope*slope))/print_stretch*0.9;
module print_cell(ix,iy,cw,ch,ox,oy,rib_width=rib) {
  // Exact shared-vertex trivalent Voronoi/trabecular lattice (iy = 3*row):
  // Every adjacent cell shares identical (ix, jy) node coordinates so trabecular struts are 100% continuous,
  // while vertical Y perturbation combines a row/column trabecular wave and local node jitter so node heights
  // vary organically across each row while keeping every roof edge safely <43° for support-free printing.
  offset(delta=-rib_width/2) polygon([
    [ox+ix*cw/2+((sin(ix*127.1+(iy+2)*311.7+pattern_seed*91.3+17)*43758.5453)-floor((sin(ix*127.1+(iy+2)*311.7+pattern_seed*91.3+17)*43758.5453))-0.5)*cw*0.17,
      oy+(1.29*floor((iy+2)/3)+((iy+2)-3*floor((iy+2)/3)>1.5 ? 1 : 0.16))*ch*0.42+((sin(ix*269.5+(iy+2)*183.3+pattern_seed*91.3+83)*43758.5453)-floor((sin(ix*269.5+(iy+2)*183.3+pattern_seed*91.3+83)*43758.5453))-0.5)*ch*0.032+sin(ix*25+floor((iy+2)/3)*103+pattern_seed*53)*ch*0.04],
    [ox+(ix-1)*cw/2+((sin((ix-1)*127.1+(iy+1)*311.7+pattern_seed*91.3+17)*43758.5453)-floor((sin((ix-1)*127.1+(iy+1)*311.7+pattern_seed*91.3+17)*43758.5453))-0.5)*cw*0.17,
      oy+(1.29*floor((iy+1)/3)+((iy+1)-3*floor((iy+1)/3)>1.5 ? 1 : 0.16))*ch*0.42+((sin((ix-1)*269.5+(iy+1)*183.3+pattern_seed*91.3+83)*43758.5453)-floor((sin((ix-1)*269.5+(iy+1)*183.3+pattern_seed*91.3+83)*43758.5453))-0.5)*ch*0.036+sin((ix-1)*25+floor((iy+1)/3)*103+pattern_seed*53)*ch*0.04],
    [ox+(ix-1)*cw/2+((sin((ix-1)*127.1+(iy-1)*311.7+pattern_seed*91.3+17)*43758.5453)-floor((sin((ix-1)*127.1+(iy-1)*311.7+pattern_seed*91.3+17)*43758.5453))-0.5)*cw*0.17,
      oy+(1.29*floor((iy-1)/3)+((iy-1)-3*floor((iy-1)/3)>1.5 ? 1 : 0.16))*ch*0.42+((sin((ix-1)*269.5+(iy-1)*183.3+pattern_seed*91.3+83)*43758.5453)-floor((sin((ix-1)*269.5+(iy-1)*183.3+pattern_seed*91.3+83)*43758.5453))-0.5)*ch*0.032+sin((ix-1)*25+floor((iy-1)/3)*103+pattern_seed*53)*ch*0.04],
    [ox+ix*cw/2+((sin(ix*127.1+(iy-2)*311.7+pattern_seed*91.3+17)*43758.5453)-floor((sin(ix*127.1+(iy-2)*311.7+pattern_seed*91.3+17)*43758.5453))-0.5)*cw*0.17,
      oy+(1.29*floor((iy-2)/3)+((iy-2)-3*floor((iy-2)/3)>1.5 ? 1 : 0.16))*ch*0.42+((sin(ix*269.5+(iy-2)*183.3+pattern_seed*91.3+83)*43758.5453)-floor((sin(ix*269.5+(iy-2)*183.3+pattern_seed*91.3+83)*43758.5453))-0.5)*ch*0.036+sin(ix*25+floor((iy-2)/3)*103+pattern_seed*53)*ch*0.04],
    [ox+(ix+1)*cw/2+((sin((ix+1)*127.1+(iy-1)*311.7+pattern_seed*91.3+17)*43758.5453)-floor((sin((ix+1)*127.1+(iy-1)*311.7+pattern_seed*91.3+17)*43758.5453))-0.5)*cw*0.17,
      oy+(1.29*floor((iy-1)/3)+((iy-1)-3*floor((iy-1)/3)>1.5 ? 1 : 0.16))*ch*0.42+((sin((ix+1)*269.5+(iy-1)*183.3+pattern_seed*91.3+83)*43758.5453)-floor((sin((ix+1)*269.5+(iy-1)*183.3+pattern_seed*91.3+83)*43758.5453))-0.5)*ch*0.032+sin((ix+1)*25+floor((iy-1)/3)*103+pattern_seed*53)*ch*0.04],
    [ox+(ix+1)*cw/2+((sin((ix+1)*127.1+(iy+1)*311.7+pattern_seed*91.3+17)*43758.5453)-floor((sin((ix+1)*127.1+(iy+1)*311.7+pattern_seed*91.3+17)*43758.5453))-0.5)*cw*0.17,
      oy+(1.29*floor((iy+1)/3)+((iy+1)-3*floor((iy+1)/3)>1.5 ? 1 : 0.16))*ch*0.42+((sin((ix+1)*269.5+(iy+1)*183.3+pattern_seed*91.3+83)*43758.5453)-floor((sin((ix+1)*269.5+(iy+1)*183.3+pattern_seed*91.3+83)*43758.5453))-0.5)*ch*0.036+sin((ix+1)*25+floor((iy+1)/3)*103+pattern_seed*53)*ch*0.04]
  ]);
}
module printable_pores(a,b,z_offset=0,slope=0,reserve_hooks=false) {
  frame=max(wall,rib*1.3);
  usable_h=b-z_offset-2*frame;
  usable_w=a+min((z_offset+frame)*slope,(b-frame)*slope)-2*frame;
  // Side-wall roof motion is radial; front/rear roof motion is circumferential.
  local_ratio=abs(slope)>0 ? (tan(overhang_angle)-abs(slope))*0.9 : roof_ratio;
  if(usable_h>rib*2 && usable_w>rib*2 && local_ratio>0) {
    eff_cell = min(40,max(30,(26+cell_size)/mesh_density));
    rows=max(1,ceil(usable_h/(eff_cell*0.65)));
    ch=usable_h/(0.542*rows+0.28);
    cw=min(ch*0.56,max(rib*2.8,min(eff_cell*0.8,(width-2*frame)/3)))*local_ratio;
    cols=ceil(max(a,a+b*slope)/cw)+1;
    // Side/bottom clipping is supported; every roof apex remains below the top frame.
    if(cw>rib*2) intersection() {
      offset(delta=-frame) outline(a,b,slope);
      translate([0,z_offset+frame]) square([max(a,a+b*slope),b-z_offset-frame]);
      union() for(row=[0:rows-1]) for(col=[-1:cols]) {
        cx=frame+(2*col+(row%2))*cw/2;
        cy=z_offset+frame+(1.29*row+0.5)*ch*0.42;
        first_hook=(width-hook_step*(hook_count-1))/2-radius;
        nearest=max(0,min(hook_count-1,floor((cx-first_hook)/hook_step+0.5)));
        // Local load-bearing pad under hooks: open below the hook anchor zone to save weight.
        // Moment-graded ribs: thicker near the floor cantilever root, lighter toward the top rim.
        hook_zone = reserve_hooks && hooks && (cy > b - hook_drop - hook_thickness - ch*0.45) && abs(cx-first_hook-nearest*hook_step)<=hook_width/2+rib+cw*0.46;
        if(!hook_zone)
          print_cell(2*col+(row%2),3*row,cw,ch,frame,z_offset+frame+ch*0.2,rib*max(0.45,1+stress_gradient*(0.12-0.28*row/max(1,rows-1))));
      }
    }
  }
}
module inset_hex(pts,d,s=1) {
  m0=[(pts[0][0]+pts[1][0])/2,(pts[0][1]+pts[1][1])/2]; l0=max(1e-6,sqrt((pts[1][0]-pts[0][0])*(pts[1][0]-pts[0][0])+(pts[1][1]-pts[0][1])*(pts[1][1]-pts[0][1])));
  m1=[(pts[1][0]+pts[2][0])/2,(pts[1][1]+pts[2][1])/2]; l1=max(1e-6,sqrt((pts[2][0]-pts[1][0])*(pts[2][0]-pts[1][0])+(pts[2][1]-pts[1][1])*(pts[2][1]-pts[1][1])));
  m2=[(pts[2][0]+pts[3][0])/2,(pts[2][1]+pts[3][1])/2]; l2=max(1e-6,sqrt((pts[3][0]-pts[2][0])*(pts[3][0]-pts[2][0])+(pts[3][1]-pts[2][1])*(pts[3][1]-pts[2][1])));
  m3=[(pts[3][0]+pts[4][0])/2,(pts[3][1]+pts[4][1])/2]; l3=max(1e-6,sqrt((pts[4][0]-pts[3][0])*(pts[4][0]-pts[3][0])+(pts[4][1]-pts[3][1])*(pts[4][1]-pts[3][1])));
  m4=[(pts[4][0]+pts[5][0])/2,(pts[4][1]+pts[5][1])/2]; l4=max(1e-6,sqrt((pts[5][0]-pts[4][0])*(pts[5][0]-pts[4][0])+(pts[5][1]-pts[4][1])*(pts[5][1]-pts[4][1])));
  m5=[(pts[5][0]+pts[0][0])/2,(pts[5][1]+pts[0][1])/2]; l5=max(1e-6,sqrt((pts[0][0]-pts[5][0])*(pts[0][0]-pts[5][0])+(pts[0][1]-pts[5][1])*(pts[0][1]-pts[5][1])));
  difference() {
    polygon(pts);
    union() {
      translate(m0) rotate(atan2(pts[1][1]-pts[0][1],pts[1][0]-pts[0][0])) translate([-l0*2,s>0?-d*6:-d]) square([l0*4,d*7]);
      translate(m1) rotate(atan2(pts[2][1]-pts[1][1],pts[2][0]-pts[1][0])) translate([-l1*2,s>0?-d*6:-d]) square([l1*4,d*7]);
      translate(m2) rotate(atan2(pts[3][1]-pts[2][1],pts[3][0]-pts[2][0])) translate([-l2*2,s>0?-d*6:-d]) square([l2*4,d*7]);
      translate(m3) rotate(atan2(pts[4][1]-pts[3][1],pts[4][0]-pts[3][0])) translate([-l3*2,s>0?-d*6:-d]) square([l3*4,d*7]);
      translate(m4) rotate(atan2(pts[5][1]-pts[4][1],pts[5][0]-pts[4][0])) translate([-l4*2,s>0?-d*6:-d]) square([l4*4,d*7]);
      translate(m5) rotate(atan2(pts[0][1]-pts[5][1],pts[0][0]-pts[5][0])) translate([-l5*2,s>0?-d*6:-d]) square([l5*4,d*7]);
    }
  }
}
module organic_pores(a,b,z_offset=0,slope=0,reserve_hooks=false,seam_offset=0,seam_dir=1,seam_v=0,h_scale=1,inset_sides=false) {
  if(print_optimized) printable_pores(a,b,z_offset,slope,reserve_hooks);
  else {
  frame = radius>0 ? max(wall,rib*1.3) : wall;
  eff_r = cell_size/mesh_density;
  r_min = radius>0 ? rib*8 : rib*3.6;
  r_knee = max(r_min+1.5, rib*4.4);
  r_cap = max(r_knee,(max(width,depth)-2*frame)/4.2);
  r = radius>0 ? min(r_cap, max(r_min, (14+cell_size)/mesh_density)) : min(r_cap, eff_r>=r_knee ? eff_r : r_min + (r_knee - r_min)*max(0,eff_r - 0.8)/max(1,r_knee - 0.8));
  cell_fn = max(24, min(42, floor(r*2.8)));
  rx = r*sqrt(3)/2*h_scale;
  ry = r*0.58;
  span = max(a,a+b*slope);
  ox = -seam_offset*seam_dir; oy = z_offset-seam_v;
  c0 = floor((seam_offset-(seam_dir<0 ? span : 0))/(2*rx))-1;
  c1 = ceil((seam_offset+(seam_dir>0 ? span : 0))/(2*rx))+1;
  r0 = floor(seam_v/(3*ry))-1;
  r1 = ceil((seam_v+b-z_offset)/(3*ry))+1;
  if(a>2*frame && b-z_offset>2*frame) intersection() {
    if(inset_sides && slope==0) translate([0,z_offset+frame]) square([a,b-z_offset-2*frame]);
    else offset(delta=-frame) intersection() { outline(a,b,slope); translate([0,z_offset]) square([span,b-z_offset]); }
    union() for(col=[c0:c1]) for(row=[r0:r1]) {
      ix=2*col+(abs(row)%2); iy=3*row;
      cx=ox+ix*rx*seam_dir; cy=oy+iy*ry;
      first_hook=(width-hook_step*(hook_count-1))/2-radius;
      nearest=max(0,min(hook_count-1,floor((cx-first_hook)/hook_step+0.5)));
      hook_zone = reserve_hooks && hooks && (cy > b - hook_drop - hook_thickness - ry*0.9) && abs(cx-first_hook-nearest*hook_step)<=hook_width/2+rib+rx*0.45;
      local_rib=rib*max(0.45,1+stress_gradient*(0.12-0.24*min(1,max(0,(cy-z_offset)/max(1,b-z_offset)))));
      hx0=ix*127.1; hx1=(ix+1)*127.1; hxm1=(ix-1)*127.1;
      hy2=(iy+2)*311.7+pattern_seed*91.3; hy1=(iy+1)*311.7+pattern_seed*91.3;
      hym1=(iy-1)*311.7+pattern_seed*91.3; hym2=(iy-2)*311.7+pattern_seed*91.3;
      cell_r = radius>0 || cell_radius<=0 ? 0 : max(0, min(cell_radius, r*0.76-local_rib/2));
      pts = [
        [ox+ix*rx*seam_dir+((sin(hx0+hy2+17)*43758.5453)-floor(sin(hx0+hy2+17)*43758.5453)-0.5)*rx*0.32*seam_dir, oy+(iy+2)*ry+((sin(hx0+hy2+83)*43758.5453)-floor(sin(hx0+hy2+83)*43758.5453)-0.5)*ry*0.48],
        [ox+(ix-1)*rx*seam_dir+((sin(hxm1+hy1+17)*43758.5453)-floor(sin(hxm1+hy1+17)*43758.5453)-0.5)*rx*0.32*seam_dir, oy+(iy+1)*ry+((sin(hxm1+hy1+83)*43758.5453)-floor(sin(hxm1+hy1+83)*43758.5453)-0.5)*ry*0.48],
        [ox+(ix-1)*rx*seam_dir+((sin(hxm1+hym1+17)*43758.5453)-floor(sin(hxm1+hym1+17)*43758.5453)-0.5)*rx*0.32*seam_dir, oy+(iy-1)*ry+((sin(hxm1+hym1+83)*43758.5453)-floor(sin(hxm1+hym1+83)*43758.5453)-0.5)*ry*0.48],
        [ox+ix*rx*seam_dir+((sin(hx0+hym2+17)*43758.5453)-floor(sin(hx0+hym2+17)*43758.5453)-0.5)*rx*0.32*seam_dir, oy+(iy-2)*ry+((sin(hx0+hym2+83)*43758.5453)-floor(sin(hx0+hym2+83)*43758.5453)-0.5)*ry*0.48],
        [ox+(ix+1)*rx*seam_dir+((sin(hx1+hym1+17)*43758.5453)-floor(sin(hx1+hym1+17)*43758.5453)-0.5)*rx*0.32*seam_dir, oy+(iy-1)*ry+((sin(hx1+hym1+83)*43758.5453)-floor(sin(hx1+hym1+83)*43758.5453)-0.5)*ry*0.48],
        [ox+(ix+1)*rx*seam_dir+((sin(hx1+hy1+17)*43758.5453)-floor(sin(hx1+hy1+17)*43758.5453)-0.5)*rx*0.32*seam_dir, oy+(iy+1)*ry+((sin(hx1+hy1+83)*43758.5453)-floor(sin(hx1+hy1+83)*43758.5453)-0.5)*ry*0.48]
      ];
      if(!hook_zone) {
        if(cell_r>r*0.24-local_rib*0.35) offset(r=cell_r,$fn=cell_fn) inset_hex(pts,local_rib/2+cell_r,seam_dir);
        else if(cell_r>0) offset(r=cell_r,$fn=cell_fn) offset(delta=-local_rib/2-cell_r) polygon(pts);
        else offset(delta=-local_rib/2) polygon(pts);
      }
    }
  }
}
}
module apertures(a,b,perforated,z_offset=0,organic_panel=false,hook_pads=false,slope=0,seam_offset=0,seam_dir=1,seam_v=0,h_scale=1,inset_sides=false,fold_span=0) {
    if(perforated && organic_panel && fold_span>0) {
      intersection() {
        translate([-1,-1]) square([fold_span/2+1,b+2]);
        organic_pores(a,b,z_offset,slope,hook_pads,seam_offset,seam_dir,seam_v,h_scale,inset_sides);
      }
      intersection() {
        translate([fold_span/2,-1]) square([a-fold_span/2+2,b+2]);
        organic_pores(a,b,z_offset,slope,hook_pads,seam_offset+fold_span*seam_dir,-seam_dir,seam_v,h_scale,inset_sides);
      }
    } else if(perforated && organic_panel) organic_pores(a,b,z_offset,slope,hook_pads,seam_offset,seam_dir,seam_v,h_scale,inset_sides);
    if(perforated && !organic_panel) {
      na = max(0,floor((a-4*wall-hole_diameter)/hole_pitch)+1);
      nb = max(0,floor((b-z_offset-4*wall-hole_diameter)/hole_pitch)+1);
      tear_slope = max(0.35, min(1.5, abs(slope)>0 ? (tan(overhang_angle)-abs(slope))*0.85 : roof_ratio));
      tear_apex = hole_diameter/(2*sin(atan(tear_slope)));
      if(na>0 && nb>0) for(i=[0:na-1]) for(j=[0:nb-1])
        translate([(a-(na-1)*hole_pitch)/2+i*hole_pitch,
          z_offset+(b-z_offset-(nb-1)*hole_pitch)/2+j*hole_pitch])
          if(print_optimized) hull() { circle(d=hole_diameter); polygon([[0,tear_apex],[-hole_diameter*0.35,0],[hole_diameter*0.35,0]]); }
          else circle(d=hole_diameter);
    }
    if(hook_pads && hooks && hook_mount==1) {
      slot_w = hook_width + 2*hook_tolerance;
      slot_h = max(hook_thickness*1.3, 3.6);
      slot_y = max(z_offset+wall+1, b - max(wall*1.2, hook_thickness*1.2) - slot_h);
      first_hook = (width-hook_step*(hook_count-1))/2-radius;
      for(i=[0:hook_count-1])
        translate([first_hook+i*hook_step-slot_w/2, slot_y]) square([slot_w, slot_h]);
    }
}
module hook_dovetail_sockets() {
  if(hooks && hook_mount==2) {
    slot_h = max(10, min(wall_height-wall*1.5, hook_drop+hook_thickness));
    slot_z = height - wall - slot_h;
    dove_d = max(1.2, wall*0.6);
    base_w = hook_width + 2*hook_tolerance;
    neck_w = max(1.8, base_w - 2*dove_d);
    for(i=[0:hook_count-1])
      translate([(width-hook_step*(hook_count-1))/2+i*hook_step, 0, slot_z])
        linear_extrude(slot_h)
          polygon([[-neck_w/2,-0.1],[neck_w/2,-0.1],[base_w/2,dove_d],[-base_w/2,dove_d]]);
  }
}
module detached_hooks() {
  if(hooks && hook_mount>0) {
    hook_r = min(hook_thickness*0.85,hook_gap*0.35,hook_drop*0.35);
    hook_fn = 8;
    slot_h1 = max(hook_thickness*1.3, 3.6);
    stem_drop = max(wall*1.2, hook_thickness*1.2);
    t_h = max(hook_thickness*1.2, 3.2);
    slot_h2 = max(10, min(wall_height-wall*1.5, hook_drop+hook_thickness));
    dove_d = max(1.2, wall*0.6);
    base_w = hook_width;
    neck_w = max(1.8, base_w - 2*dove_d);
    tenon_d = max(0.4, dove_d - hook_tolerance);
    hook_pitch_x = max(hook_gap+3*hook_thickness+wall+14, base_w+14);
    base_y = -(hook_gap+hook_thickness+14);
    for(i=[0:hook_count-1])
      translate([(width-(hook_count-1)*hook_pitch_x)/2+i*hook_pitch_x, base_y, 0]) {
        if(hook_mount==1) {
          linear_extrude(max(1, hook_width - 2*hook_tolerance)) union() {
            translate([-hook_gap-hook_thickness, -hook_drop]) square([hook_thickness, hook_drop+hook_thickness]);
            translate([-hook_gap-hook_thickness, 0]) square([hook_gap+2*hook_thickness+wall+hook_tolerance, hook_thickness]);
            translate([0, -stem_drop-slot_h1]) square([wall+hook_tolerance+hook_thickness, hook_thickness]);
            translate([wall+hook_tolerance, -stem_drop-slot_h1-t_h]) square([hook_thickness, stem_drop+slot_h1+t_h]);
            translate([wall+hook_tolerance+hook_thickness, -stem_drop-slot_h1-t_h]) square([hook_thickness*0.9, t_h]);
          }
        } else if(hook_mount==2) {
          linear_extrude(hook_width) union() {
            translate([-hook_gap-hook_thickness, -hook_drop]) square([hook_thickness, hook_drop+hook_thickness]);
            translate([-hook_gap-hook_thickness, 0]) square([hook_gap+hook_thickness, hook_thickness]);
            translate([-hook_thickness, -slot_h2+hook_thickness]) square([hook_thickness, slot_h2]);
            if(hook_chamfer) {
              polygon([[-hook_thickness,0],[-hook_gap,0],[-hook_thickness,-min(hook_drop*0.95,max(0.1,hook_gap-hook_thickness))]]);
              polygon([[-hook_gap-hook_thickness,-hook_drop],[-hook_gap,-hook_drop],[-hook_gap,-hook_drop+hook_thickness]]);
            } else if(hook_gap>hook_thickness+hook_r*2) {
              difference() { translate([-hook_thickness-hook_r,-hook_r]) square([hook_r+0.02,hook_r+0.02]); translate([-hook_thickness-hook_r,-hook_r]) circle(r=hook_r,$fn=hook_fn); }
              difference() { translate([-hook_gap-0.02,-hook_r]) square([hook_r+0.02,hook_r+0.02]); translate([-hook_gap+hook_r,-hook_r]) circle(r=hook_r,$fn=hook_fn); }
            }
          }
          hull() {
            translate([-0.02, -slot_h2+hook_thickness+hook_tolerance/2, (hook_width-neck_w)/2])
              cube([0.04, max(2, slot_h2-hook_tolerance), neck_w]);
            translate([tenon_d-0.04, -slot_h2+hook_thickness+hook_tolerance/2, 0])
              cube([0.04, max(2, slot_h2-hook_tolerance), base_w]);
          }
        }
      }
  }
}
module panel(a,b,thickness,perforated,z_offset=0,organic_panel=false,hook_pads=false,slope=0,seam_offset=0,seam_dir=1,seam_v=0,h_scale=1,inset_sides=false,fold_span=0) {
  linear_extrude(thickness) difference() { outline(a,b,slope); apertures(a,b,perforated,z_offset,organic_panel,hook_pads,slope,seam_offset,seam_dir,seam_v,h_scale,inset_sides,fold_span); }
}
// Positive front_angle opens the front outward; the back stays vertical.
module footprint() { if(radius>0) translate([radius,radius]) offset(r=radius) square([width-2*radius,depth-2*radius]); else square([width,depth]); }
module floor_pores() {
  frame=print_optimized || radius>0 ? max(wall,floor_rib*1.25) : wall;
  eff_floor_r=floor_cell_size/mesh_density;
  r_floor_min=(radius>0 || print_optimized) ? floor_rib*7.5 : floor_rib*3.6;
  r_floor_knee=max(r_floor_min+1.5, floor_rib*4.4);
  r_floor_cap=max(r_floor_knee,(max(width,depth)-2*frame)/2.4);
  r=(radius>0 || print_optimized) ? min(r_floor_cap, max(r_floor_min, (8+floor_cell_size*0.58)/mesh_density)) : min(r_floor_cap, eff_floor_r>=r_floor_knee ? eff_floor_r : r_floor_min + (r_floor_knee - r_floor_min)*max(0,eff_floor_r - 0.8)/max(1,r_floor_knee - 0.8));
  floor_fn=max(24, min(42, floor(r*2.8)));
  ry=r*(bend_radius>0 && !print_optimized ? min(1.35,max(0.75,1+(bend_reverse ? -0.5 : 0.5)*depth/bend_radius)) : 1);
  ox=width/2; oy=depth/2;
  nc=ceil((width-2*frame)/(3*r))+1;
  nr=ceil((depth-2*frame)/(sqrt(3)*ry))+1;
  difference() {
    intersection() {
      offset(delta=-frame) footprint();
      union() for(col=[-nc:nc]) for(row=[-nr:nr]) {
        ix=3*col; iy=2*row+(abs(col)%2);
        // Plate-stress grading: thicker ribs near the perimeter wall junction, lighter in the center span.
        local_floor_rib=floor_rib*max(0.45,1+stress_gradient*(-0.18+0.32*min(1,max(abs(ix*r)/width,abs(iy*sqrt(3)*ry)/depth))));
        floor_cell_r = radius>0 || print_optimized || cell_radius<=0 ? 0 : max(0, min(cell_radius, r*0.76-local_floor_rib/2));
        fpts = [
          [ox+(ix+2)*r/2+((sin((ix+2)*127.1+(iy+0)*311.7+pattern_seed*91.3+17)*43758.5453)-floor((sin((ix+2)*127.1+(iy+0)*311.7+pattern_seed*91.3+17)*43758.5453))-0.5)*r*0.28, oy+(iy+0)*sqrt(3)*ry/2+((sin((ix+2)*127.1+(iy+0)*311.7+pattern_seed*91.3+83)*43758.5453)-floor((sin((ix+2)*127.1+(iy+0)*311.7+pattern_seed*91.3+83)*43758.5453))-0.5)*ry*0.28],
          [ox+(ix+1)*r/2+((sin((ix+1)*127.1+(iy-1)*311.7+pattern_seed*91.3+17)*43758.5453)-floor((sin((ix+1)*127.1+(iy-1)*311.7+pattern_seed*91.3+17)*43758.5453))-0.5)*r*0.28, oy+(iy-1)*sqrt(3)*ry/2+((sin((ix+1)*127.1+(iy-1)*311.7+pattern_seed*91.3+83)*43758.5453)-floor((sin((ix+1)*127.1+(iy-1)*311.7+pattern_seed*91.3+83)*43758.5453))-0.5)*ry*0.28],
          [ox+(ix-1)*r/2+((sin((ix-1)*127.1+(iy-1)*311.7+pattern_seed*91.3+17)*43758.5453)-floor((sin((ix-1)*127.1+(iy-1)*311.7+pattern_seed*91.3+17)*43758.5453))-0.5)*r*0.28, oy+(iy-1)*sqrt(3)*ry/2+((sin((ix-1)*127.1+(iy-1)*311.7+pattern_seed*91.3+83)*43758.5453)-floor((sin((ix-1)*127.1+(iy-1)*311.7+pattern_seed*91.3+83)*43758.5453))-0.5)*ry*0.28],
          [ox+(ix-2)*r/2+((sin((ix-2)*127.1+(iy+0)*311.7+pattern_seed*91.3+17)*43758.5453)-floor((sin((ix-2)*127.1+(iy+0)*311.7+pattern_seed*91.3+17)*43758.5453))-0.5)*r*0.28, oy+(iy+0)*sqrt(3)*ry/2+((sin((ix-2)*127.1+(iy+0)*311.7+pattern_seed*91.3+83)*43758.5453)-floor((sin((ix-2)*127.1+(iy+0)*311.7+pattern_seed*91.3+83)*43758.5453))-0.5)*ry*0.28],
          [ox+(ix-1)*r/2+((sin((ix-1)*127.1+(iy+1)*311.7+pattern_seed*91.3+17)*43758.5453)-floor((sin((ix-1)*127.1+(iy+1)*311.7+pattern_seed*91.3+17)*43758.5453))-0.5)*r*0.28, oy+(iy+1)*sqrt(3)*ry/2+((sin((ix-1)*127.1+(iy+1)*311.7+pattern_seed*91.3+83)*43758.5453)-floor((sin((ix-1)*127.1+(iy+1)*311.7+pattern_seed*91.3+83)*43758.5453))-0.5)*ry*0.28],
          [ox+(ix+1)*r/2+((sin((ix+1)*127.1+(iy+1)*311.7+pattern_seed*91.3+17)*43758.5453)-floor((sin((ix+1)*127.1+(iy+1)*311.7+pattern_seed*91.3+17)*43758.5453))-0.5)*r*0.28, oy+(iy+1)*sqrt(3)*ry/2+((sin((ix+1)*127.1+(iy+1)*311.7+pattern_seed*91.3+83)*43758.5453)-floor((sin((ix+1)*127.1+(iy+1)*311.7+pattern_seed*91.3+83)*43758.5453))-0.5)*ry*0.28]
        ];
        if(floor_cell_r>r*0.24-local_floor_rib*0.35) offset(r=floor_cell_r,$fn=floor_fn) inset_hex(fpts,local_floor_rib/2+floor_cell_r,-1);
        else if(floor_cell_r>0) offset(r=floor_cell_r,$fn=floor_fn) offset(delta=-local_floor_rib/2-floor_cell_r) polygon(fpts);
        else offset(delta=-local_floor_rib/2) polygon(fpts);
      }
    }
    if(dividers>0) for(i=[1:dividers])
      translate([divider_margin+i*divider_step-wall/2-floor_rib*0.8,0]) square([wall+1.6*floor_rib,depth]);
  }
}
module rounded_outline(w,d,r) {
  if(r>0) translate([r,r]) offset(r=r) square([w-2*r,d-2*r]);
  else square([w,d]);
}
front_stretch = bend_radius>0 ? max(0.35,1+(bend_reverse ? -1 : 1)*(depth+0.5*wall_height*slope)/bend_radius) : 1;
module rounded_wall_shell() {
  difference() {
    hull() {
      translate([0,0,floor]) linear_extrude(0.05) rounded_outline(width,depth,radius);
      translate([0,0,height-0.05]) linear_extrude(0.05)
        rounded_outline(width,depth+wall_height*slope,radius);
    }
    hull() {
      translate([wall,wall,floor-1]) linear_extrude(0.05)
        rounded_outline(width-2*wall,depth-2*wall-slope,inner_radius);
      translate([wall,wall,height+1]) linear_extrude(0.05)
        rounded_outline(width-2*wall,depth-2*wall+(wall_height+1)*slope,inner_radius);
    }
    translate([radius,-1,floor]) rotate([90,0,0]) translate([0,0,-wall-2]) linear_extrude(wall+2)
      apertures(width-2*radius,wall_height,porous && organic,0,organic,true,0,-width/2+radius,1,-depth/2,1);
    translate([radius,depth+1,floor]) multmatrix([[1,0,0,0],[0,1,slope,0],[0,0,1,0],[0,0,0,1]])
      rotate([90,0,0]) linear_extrude(wall+2) apertures(width-2*radius,wall_height,porous,0,organic,false,0,-width/2+radius,1,-depth/2,1);
    translate([-1,radius,floor]) rotate([90,0,90]) linear_extrude(wall+2)
      apertures(depth-2*radius,wall_height,porous,0,organic,false,slope,-width/2+radius,-1,-depth/2,1,false,depth-2*radius);
    translate([width-wall-1,radius,floor]) rotate([90,0,90]) linear_extrude(wall+2)
      apertures(depth-2*radius,wall_height,porous,0,organic,false,slope,width/2-radius,1,-depth/2,1,false,depth-2*radius);
  }
}
module walls() {
  difference() {
    if(radius>0) rounded_wall_shell();
    else union() {
      translate([0,0,floor]) rotate([90,0,0]) translate([0,0,-wall])
        panel(width,wall_height,wall,porous && organic,0,organic,true,0,-width/2,1,-depth/2,1);
      translate([0,depth,floor]) multmatrix([[1,0,0,0],[0,1,slope,0],[0,0,1,0],[0,0,0,1]])
        rotate([90,0,0]) panel(width,wall_height,wall,porous,0,organic,false,0,-width/2,1,-depth/2,1);
      translate([0,0,floor]) rotate([90,0,90]) panel(depth,wall_height,wall,porous,0,organic,false,slope,-width/2+2*wall,-1,-depth/2,1,false,depth);
      translate([width-wall,0,floor]) rotate([90,0,90]) panel(depth,wall_height,wall,porous,0,organic,false,slope,width/2-2*wall,1,-depth/2,1,false,depth);
    }
    hook_dovetail_sockets();
  }
}
module attached_hooks() {
  if(hooks && hook_mount==0) {
    hook_r = min(hook_thickness*0.85,hook_gap*0.35,hook_drop*0.35);
    hook_fn = 8;
    for(i=[0:hook_count-1])
      translate([(width-hook_step*(hook_count-1))/2+i*hook_step-hook_width/2,0,0]) union() {
        translate([0,-hook_gap-hook_thickness,height-hook_thickness]) cube([hook_width,hook_gap+hook_thickness+wall,hook_thickness]);
        translate([0,-hook_gap-hook_thickness,height-hook_drop-hook_thickness]) cube([hook_width,hook_thickness,hook_drop+hook_thickness]);
        translate([0,0,height-hook_drop-hook_thickness]) rotate([90,0,90]) linear_extrude(hook_width) union() {
          if(hook_chamfer) {
            polygon([[0,hook_drop],[-hook_gap,hook_drop],[0,hook_drop-min(hook_drop*0.95,hook_gap)]]);
            polygon([[-hook_gap-hook_thickness,0],[-hook_gap,0],[-hook_gap,-hook_thickness]]);
          } else {
            difference() { translate([-hook_r,hook_drop-hook_r]) square([hook_r+0.02,hook_r+0.02]); translate([-hook_r,hook_drop-hook_r]) circle(r=hook_r,$fn=hook_fn); }
            difference() { translate([-hook_gap-0.02,hook_drop-hook_r]) square([hook_r+0.02,hook_r+0.02]); translate([-hook_gap+hook_r,hook_drop-hook_r]) circle(r=hook_r,$fn=hook_fn); }
          }
        }
      }
  }
}
module assembled_box() { union() {
  linear_extrude(floor) difference() {
    footprint();
    if(floor_mesh) floor_pores();
    else if(drain) {
      na=max(0,floor((width-4*wall-hole_diameter)/hole_pitch)+1);
      nb=max(0,floor((depth-4*wall-hole_diameter)/hole_pitch)+1);
      if(na>0 && nb>0) intersection() {
        offset(delta=-wall) footprint();
        union() for(i=[0:na-1]) for(j=[0:nb-1])
          translate([(width-(na-1)*hole_pitch)/2+i*hole_pitch,(depth-(nb-1)*hole_pitch)/2+j*hole_pitch]) circle(d=hole_diameter);
      }
    }
  }
  walls();
  if(dividers>0) for(i=[1:dividers])
    translate([divider_margin+i*divider_step-wall/2,wall-0.25,floor-0.1]) rotate([90,0,90])
      panel(depth-2*wall+0.5-0.5*slope,wall_height+0.1,wall,porous && radius==0,0,organic,false,slope);
  attached_hooks();
} }
module straight_box() {
  if(radius>0 || print_optimized || !porous || !organic) assembled_box();
  else color([0.26,0.52,0.96]) {
    if(floor_mesh || drain) {
      translate([wall,wall,0]) linear_extrude(floor) difference() {
        square([width-2*wall,depth-2*wall]);
        if(floor_mesh) translate([-wall,-wall]) floor_pores();
        else if(drain) {
          na=max(0,floor((width-4*wall-hole_diameter)/hole_pitch)+1);
          nb=max(0,floor((depth-4*wall-hole_diameter)/hole_pitch)+1);
          if(na>0 && nb>0) translate([-wall,-wall]) intersection() {
            offset(delta=-wall) footprint();
            union() for(i=[0:na-1]) for(j=[0:nb-1])
              translate([(width-(na-1)*hole_pitch)/2+i*hole_pitch,(depth-(nb-1)*hole_pitch)/2+j*hole_pitch]) circle(d=hole_diameter);
          }
        }
      }
      translate([0,depth,0]) multmatrix([[1,0,0,0],[0,1,slope,0],[0,0,1,0],[0,0,0,1]])
        rotate([90,0,0]) panel(width,height,wall,porous,0,organic,false,0,-width/2,1,-depth/2,1);
      translate([0,wall,0]) rotate([90,0,90])
        panel(depth-2*wall,height,wall,porous,0,organic,false,slope,-width/2+wall,-1,-depth/2,1,true,depth-2*wall);
      translate([width-wall,wall,0]) rotate([90,0,90])
        panel(depth-2*wall,height,wall,porous,0,organic,false,slope,width/2-wall,1,-depth/2,1,true,depth-2*wall);
      if(dividers>0) for(i=[1:dividers])
        translate([divider_margin+i*divider_step-wall/2,wall,floor]) rotate([90,0,90])
          panel(depth-2*wall-0.5*slope,wall_height,wall,porous,0,organic,false,slope);
      difference() {
        translate([0,0,0]) rotate([90,0,0]) translate([0,0,-wall])
          panel(width,height,wall,porous && organic,0,organic,true,0,-width/2,1,-depth/2,1);
        hook_dovetail_sockets();
      }
    } else {
      linear_extrude(floor) footprint();
      translate([0,depth,floor]) multmatrix([[1,0,0,0],[0,1,slope,0],[0,0,1,0],[0,0,0,1]])
        rotate([90,0,0]) panel(width,wall_height,wall,porous,0,organic,false,0,-width/2,1,-depth/2,1);
      translate([0,wall,floor]) rotate([90,0,90])
        panel(depth-2*wall,wall_height,wall,porous,0,organic,false,slope,-width/2+wall,-1,-depth/2,1,true,depth-2*wall);
      translate([width-wall,wall,floor]) rotate([90,0,90])
        panel(depth-2*wall,wall_height,wall,porous,0,organic,false,slope,width/2-wall,1,-depth/2,1,true,depth-2*wall);
      if(dividers>0) for(i=[1:dividers])
        translate([divider_margin+i*divider_step-wall/2,wall,floor]) rotate([90,0,90])
          panel(depth-2*wall-0.5*slope,wall_height,wall,porous,0,organic,false,slope);
      difference() {
        translate([0,0,floor]) rotate([90,0,0]) translate([0,0,-wall])
          panel(width,wall_height,wall,porous && organic,0,organic,true,0,-width/2,1,-depth/2,1);
        hook_dovetail_sockets();
      }
    }
    attached_hooks();
  }
}
// viewer_bend is a native viewer extension; change these settings to regenerate the curved mesh.
bend_step = width/min(bend_segments, porous || floor_mesh ? 14 : bend_segments);
if(bend_radius>0) viewer_bend(radius=bend_radius,center=width/2,step=bend_step,reverse=bend_reverse) straight_box();
else straight_box();
if(hooks && hook_mount>0) {
  if(radius>0 || print_optimized || !porous || !organic) detached_hooks();
  else color([0.26,0.52,0.96]) detached_hooks();
}
"#;

pub fn emit_legacy_box_scad(p: &LegacyBoxParams) -> String {
    let vars = [
        format!("width = {};", js_num(p.width)),
        format!("depth = {};", js_num(p.depth)),
        format!("height = {};", js_num(p.height)),
        format!("wall = {};", js_num(p.wall)),
        format!("floor = {};", js_num(p.floor)),
        format!("porous = {};", p.porous),
        format!("corner_radius = {};", js_num(p.corner_radius)),
        format!("front_angle = {};", js_num(p.front_angle)),
        format!("bend_radius = {};", js_num(p.bend_radius)),
        format!("bend_reverse = {};", p.bend_reverse),
        format!("bend_segments = {};", p.bend_segments),
        format!("organic = {};", p.organic),
        format!("cell_size = {};", js_num(p.cell_size)),
        format!("cell_radius = {};", js_num(p.cell_radius)),
        format!("rib = {};", js_num(p.rib)),
        format!("stress_gradient = {};", js_num(p.stress_gradient)),
        format!("mesh_density = {};", js_num(p.mesh_density)),
        format!("print_optimized = {};", p.print_optimized),
        format!("overhang_angle = {};", js_num(p.overhang_angle)),
        format!("pattern_seed = {};", p.pattern_seed),
        format!("hole_diameter = {};", js_num(p.hole_diameter)),
        format!("hole_pitch = {};", js_num(p.hole_pitch)),
        format!("floor_mesh = {};", p.floor_mesh),
        format!("floor_cell_size = {};", js_num(p.floor_cell_size)),
        format!("floor_rib = {};", js_num(p.floor_rib)),
        format!("dividers = {};", p.dividers),
        format!("drain = {};", p.drain),
        format!("hooks = {};", p.hooks),
        format!("hook_count = {};", p.hook_count),
        format!("hook_width = {};", js_num(p.hook_width)),
        format!("hook_thickness = {};", js_num(p.hook_thickness)),
        format!("hook_gap = {};", js_num(p.hook_gap)),
        format!("hook_drop = {};", js_num(p.hook_drop)),
        format!("hook_spacing = {};", js_num(p.hook_spacing)),
        format!("hook_chamfer = {};", p.hook_chamfer),
        format!("hook_mount = {};", p.hook_mount),
        format!("hook_tolerance = {};", js_num(p.hook_tolerance)),
    ]
    .join("\n");

    format!(
        "// Organizer box. External dimensions in mm; organic skeletal walls.\n// Generic rail hooks: measure your rail. No load rating or physical fit test.\n{vars}\n{BOX_GEOMETRY_SOURCE}"
    )
}

pub fn generate_legacy_box_value(raw: &Value) -> Result<String, String> {
    let (legacy, _) = parse_legacy_box_value(raw)?;
    Ok(emit_legacy_box_scad(&legacy))
}
