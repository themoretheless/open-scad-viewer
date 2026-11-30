"""Exact endpoint sums for the ideal circular solids in steinmetz-independent."""
from fractions import Fraction as F
from math import isqrt


def extent(radius, y):
    # Bracket the square root on a dyadic grid using integer arithmetic.
    radicand = radius**2 - y**2
    return sqrt_bounds(radicand)


def sqrt_bounds(radicand):
    denominator = 1 << 40
    units = radicand * denominator**2
    n = isqrt(units.numerator // units.denominator)
    exact = n*n == units
    return F(n, denominator), F(n + int(not exact), denominator)


def clip(points, nx, nz, limit):
    result = []
    for a, b in zip(points, points[1:] + points[:1]):
        da = nx*a[0] + nz*a[1] - limit
        db = nx*b[0] + nz*b[1] - limit
        if da <= 0:
            result.append(a)
        if da*db < 0:
            t = da/(da-db)
            result.append(tuple(u+t*(v-u) for u, v in zip(a,b)))
    return result


def section(width, radius, bottom, top, xmin=None, axial_limit=10):
    polygon = [(-width,bottom),(width,bottom),(width,top),(-width,top)]
    if xmin is not None:
        polygon = clip(polygon,-1,0,-xmin)
    # B's end caps and side walls in the xz plane, at fixed y.
    for nx,nz,limit in [(4,3,axial_limit),(-4,-3,axial_limit),(-3,4,5*radius),(3,-4,5*radius)]:
        polygon = clip(polygon,nx,nz,limit)
    return abs(sum((a*d-b*c for (a,b),(c,d) in
                   zip(polygon,polygon[1:]+polygon[:1])), F(0)))/2


def volume(intervals=4096, bottom=F(1,4), top=F(9,4), xmin=None):
    radius = F(3,4)
    step = radius/intervals
    lower = upper = F(0)
    # Fixed cap planes and shrinking radial spans make sections nested on y>=0.
    # Round each area outward before accumulation to bound denominator growth.
    grid = 1 << 40
    for i in range(intervals+1):
        y = i*step
        x, z = extent(F(1),y), extent(radius,y)
        if i:
            lower += (section(x[0],z[0],bottom,top,xmin)*grid).__floor__()
        if i < intervals:
            upper += (section(x[1],z[1],bottom,top,xmin)*grid).__ceil__()
    return tuple(v * 2*125*step/grid for v in (lower,upper))


def unit_weight_volume(bottom,top,xmin=None,intervals=8192):
    # For the polynomial quadrant, y=r(2t-t²) and x=r(1-t²).
    def width(r,y):
        gap=r-y
        return tuple(2*v-gap for v in sqrt_bounds(r*gap))
    step=F(5,intervals)
    grid=1 << 40
    sums=[0,0]
    for i in range(intervals+1):
        y=i*step
        x=width(F(105,16),y)
        n=width(F(5),y)
        if i:
            sums[0]+=(section(x[0],n[0],bottom,top,xmin,100)*grid).__floor__()
        if i<intervals:
            sums[1]+=(section(x[1],n[1],bottom,top,xmin,100)*grid).__ceil__()
    return tuple(v*2*step/grid for v in sums)


def cap_contacts(height):
    """Isolate wall/wall contacts on a cap of A in unscaled coordinates."""
    # Subtract x²+y²=1 and ((4z-3x)/5)²+y²=9/16.
    # Each retained x strictly inside (-1,1) supplies a reflected pair in y.
    def polynomial(x):
        return 25*x*x - (4*height-3*x)**2 - 25*F(7,16)
    vertex = -3*height/4
    breaks = sorted({F(-1),F(1),max(F(-1),min(F(1),vertex))})
    roots = []
    for lo,hi in zip(breaks,breaks[1:]):
        if polynomial(lo)*polynomial(hi) >= 0:
            continue
        for _ in range(48):
            mid=(lo+hi)/2
            if polynomial(lo)*polynomial(mid)<=0:
                hi=mid
            else:
                lo=mid
        # B's axial coordinate is linear in x on this cap.
        assert -2<(4*lo+3*height)/5<=(4*hi+3*height)/5<2
        roots.append((lo,hi))
    return roots


def end_cap_two_wall_probe(intervals=2048, bottom=F(237, 8), top=F(119, 4)):
    """Enclose probe material in each stock and their overlap with endpoint sums."""
    xmin, xmax = F(-32), F(-26)
    assert bottom < top
    rectangle = [(xmin, bottom), (xmax, bottom), (xmax, top), (xmin, top)]
    step = F(3, intervals)
    sums = [[F(0), F(0)] for _ in range(3)]
    strict_witness = [False, False]
    for i in range(intervals + 1):
        y = 40 + i * step
        lower_areas = []
        for side in range(2):
            if (side == 0 and i == 0) or (side == 1 and i == intervals):
                continue
            def width(radius):
                gap = radius - y
                return 2 * sqrt_bounds(radius * gap)[side] - gap
            a = clip(rectangle, -1, 0, width(48))
            # The positive normal coordinate of B is (4z-3x)/5.
            # Throughout the probe its axial coordinate is between B's end caps.
            limit = 5 * width(55)
            polygons = (a, clip(rectangle, -3, 4, limit), clip(a, -3, 4, limit))
            areas = []
            for totals, polygon in zip(sums, polygons):
                twice_area = sum((x*w-z*v for (x,z),(v,w) in
                                  zip(polygon, polygon[1:] + polygon[:1])), F(0))
                area = abs(twice_area) / 2
                totals[side] += area * step
                areas.append(area)
            if side == 0:
                lower_areas = areas
            elif lower_areas:
                # Strict separation on one interior slice persists on an open
                # interval by continuity, even for a very thin removed lens.
                for stock in range(2):
                    strict_witness[stock] |= lower_areas[stock] > areas[2]
    a, b, overlap = sums
    assert 0 < overlap[0] <= overlap[1]
    assert all(overlap[k] <= min(a[k], b[k]) for k in range(2))
    assert all(strict_witness)
    return sums


def two_wall_section_carriers(y):
    """Recover the cycle of active boundary surfaces on a probe Y section."""
    y = F(y)
    def widths(radius):
        gap = radius - y
        return tuple(2*v-gap for v in sqrt_bounds(radius*gap))
    rectangle = [(F(x), z) for x,z in [(-32,F(237,8)),(-26,F(237,8)),
                                        (-26,F(119,4)),(-32,F(119,4))]]
    cycles = []
    for width in widths(48):
        for reach in widths(55):
            poly = clip(clip(rectangle, -1, 0, width), -3, 4, 5*reach)
            supports = [(-1,0,32,"xmin"),(1,0,-26,"xmax"),(0,-1,-F(237,8),"bottom"),
                        (0,1,F(119,4),"top"),(-1,0,width,"A"),(-3,4,5*reach,"B")]
            cycle = []
            for p,r in zip(poly,poly[1:]+poly[:1]):
                labels = [label for a,b,c,label in supports
                          if all(a*x+b*z==c for x,z in (p,r))]
                assert len(labels)==1
                cycle.append(labels[0])
            cycles.append(min((cycle[i:]+cycle[:i] for i in range(len(cycle))), default=[]))
    assert all(cycle==cycles[0] for cycle in cycles)
    return cycles[0]


if __name__ == "__main__":
    for station, expected in [("40", ["A","bottom","xmax","top","B"]),
                              ("42", ["A","bottom","xmax","top","B"]),
                              ("42.985", ["A","bottom","xmax","B"]), ("43", [])]:
        assert two_wall_section_carriers(station) == expected

    stocks = end_cap_two_wall_probe()
    assert stocks[2][1] < min(stocks[0][0], stocks[1][0])
    for label, bounds in zip(("A", "B", "overlap"), stocks):
        print("End cap two-wall probe", label, *(float(v) for v in bounds))

    layer = end_cap_two_wall_probe(8192, F(59, 2), F(1897, 64))[2]
    difference = [F("2.0396629261") - F("0.8806156753"),
                  F("2.0397812975") - F("0.8805641466")]
    assert max(layer[0], difference[0]) <= min(layer[1], difference[1])
    print("Nested-cap remainder", *(float(v) for v in layer))

    lo, hi = volume()
    print(f"{lo} <= V <= {hi} mm^3")
    print(f"{float(lo):.9f} .. {float(hi):.9f}")
    lower = cap_contacts(F(1,4))
    assert len(lower)==1 and not cap_contacts(F(9,4))
    print(f"Lower cap: two contacts, world x near {5*float(lower[0][0]):.9f} mm; upper cap: none")

    clipped = volume(bottom=F(3,10))
    print("Lower cap raised to 1.5 mm:", *(float(v) for v in clipped))

    # Remove the interior axial slab 1.5 <= z <= 2 mm in world coordinates.
    lower_piece = volume(top=F(3,10))
    upper_piece = volume(bottom=F(2,5))
    removed = volume(bottom=F(3,10), top=F(2,5))
    assert all(piece[0] > 0 for piece in (lower_piece, removed, upper_piece))
    assert sum(piece[0] for piece in (lower_piece, removed, upper_piece)) <= hi
    assert sum(piece[1] for piece in (lower_piece, removed, upper_piece)) >= lo
    for label,piece in [('lower',lower_piece),('upper',upper_piece)]:
        print(label, *(float(v) for v in piece))

    wider_lower = volume(top=F(11,40))
    wider_upper = volume(bottom=F(17,40))
    for original, trimmed in [(lower_piece,wider_lower), (upper_piece,wider_upper)]:
        assert 0 < trimmed[0] <= trimmed[1] < original[0]
        print("After widening the cut:", *(float(v) for v in trimmed))

    # Additional slot from 2.125 to 2.25 mm separates the upper component.
    middle_band = volume(bottom=F(2,5), top=F(17,40))
    second_slot = volume(bottom=F(17,40), top=F(9,20))
    upper_tail = volume(bottom=F(9,20))
    assert sum(v[0] for v in [middle_band,second_slot,upper_tail]) <= upper_piece[1]
    assert sum(v[1] for v in [middle_band,second_slot,upper_tail]) >= upper_piece[0]
    for label,part in [('middle',middle_band),('upper tail',upper_tail)]:
        print(label, *(float(v) for v in part))

    notch = volume(bottom=F(3,10),top=F(2,5),xmin=F(4,5))
    assert 0 < notch[0] <= notch[1] < removed[0]
    print("Side notch", *(float(v) for v in notch))
    expanded_notch = volume(bottom=F(11,40),top=F(17,40),xmin=F(4,5))
    assert expanded_notch[0] > notch[1]
    print("Expanded side notch", *(float(v) for v in expanded_notch))

    deep = volume(bottom=F(3,10),top=F(2,5),xmin=F(3,5))
    assert notch[1] < deep[0] <= deep[1] < removed[0]
    print("Two-wall pocket", *(float(v) for v in deep))
    for level in [F(3,10), F(2,5)]:
        roots = cap_contacts(level)
        assert len(roots)==1 and F(3,5)<roots[0][0]<roots[0][1]<1
        back_y = extent(F(3,4),abs((4*level-3*F(3,5))/5))
        assert back_y[1]<extent(F(1),F(3,5))[0]
        print("Cut plane",float(5*level),"transition x",float(5*roots[0][0]),"back y",float(5*back_y[0]))

    # At fixed x, the vertical circle fixes |y|. B fixes the two normal
    # coordinates and hence both possible heights, each with reflected y.
    crossing_x = F(27,40)
    crossing_y = extent(F(1),crossing_x)
    normal_squared = F(3,4)**2 - (1-crossing_x**2)
    assert normal_squared > 0
    # sqrt(n²) = extent(r_B, |y|); bound using both enclosed y endpoints.
    normal = (extent(F(3,4),crossing_y[1])[0], extent(F(3,4),crossing_y[0])[1])
    low_root = tuple((3*crossing_x-n)/4 for n in reversed(tuple(5*v for v in normal)))
    high_root = tuple((3*crossing_x+5*n)/4 for n in normal)
    assert F(3,10)<low_root[0]<=low_root[1]<F(2,5)<high_root[0]
    print("Back plane contacts, world |y|, z:",*(float(5*v) for v in (*crossing_y,*low_root)))
    crossing_cut = volume(bottom=F(3,10),top=F(2,5),xmin=crossing_x)
    assert notch[1]<crossing_cut[0]<=crossing_cut[1]<deep[0]
    print("Back plane crossing pocket volume:",*(float(v) for v in crossing_cut))

    common=unit_weight_volume(F(7,4),F(71,4))
    for lo,hi in [(F(285,128),F(5,2)),(F(2),F(285,128))]:
        removed=unit_weight_volume(lo,hi,F(315,64))
        print("Coincident pocket retained volume",float(common[0]-removed[1]),float(common[1]-removed[0]))
