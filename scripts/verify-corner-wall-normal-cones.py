"""Refine zero wall bounds for the oriented eight-edge fixture using exact normal cones."""
import argparse
import gzip
import hashlib
import itertools
import math
import json
import runpy
from fractions import Fraction
from pathlib import Path

helpers = runpy.run_path(str(Path(__file__).with_name('verify-eight-edge-panel-curvature.py')))
encode, derivative, cross, halves = (helpers[k] for k in ('encode','derivative','cross','halves'))
axes = [a for a in itertools.product((-1,0,1),repeat=3) if next((x for x in a if x),0)==1]
octants = list(itertools.product((-1,1),repeat=3))


def nonnegative(poly, depth=0):
    if not poly:
        return True
    terms = poly.to_dict()
    if min(terms.values()) >= 0:
        return True
    if terms.get((0,0),0) < 0 or depth == 6:
        return False
    return all(nonnegative(q,depth+1) for q in halves(poly,depth%2))


def normal_field(face, reversed_use):
    s = face['surface']
    net = s['controlPoints']
    for name,count in [('U',len(net)),('V',len(net[0]))]:
        if (s['degree'+name] != count-1 or s['knots'+name] != [0]*count+[1]*count
                or s['periodic'+name]):
            raise ValueError('Expected a unit Bezier chart')
    if any(w != 1 for row in s['weights'] for w in row):
        raise ValueError('Expected polynomial weights')
    scale = max(x.as_integer_ratio()[1] for row in net for point in row for x in point)
    coords = [[[int(Fraction(p[k])*scale) for p in row] for row in net] for k in range(3)]
    normal = cross(*[[encode(derivative(c,axis)) for c in coords] for axis in range(2)])
    if len({(n.a,n.b) for n in normal}) != 1:
        raise ValueError('Expected common denominator in normal coordinates')
    polys = [n.p*(-1 if reversed_use else 1) for n in normal]
    center = [sum(p.to_dict().values()) for p in polys]
    norm_tests = [sum(k*p for k,p in zip(sign,polys)) for sign in octants]
    return polys, center, norm_tests


def sign_proven(field, direction):
    polys, center, norm_tests = field
    magnitude = 1 + math.isqrt(sum(x*x for x in direction))
    if sum(a*c for a,c in zip(direction,center)) <= 0:
        return False
    projected = 1000*sum(a*p for a,p in zip(direction,polys))
    return all(nonnegative(projected-magnitude*test) for test in norm_tests)


def unit_center(field):
    c = field[1]
    scaled = [float(Fraction(int(x), max(abs(int(v)) for v in c))) for x in c]
    length = math.hypot(*scaled)
    return [t/length for t in scaled]


def trimmed_bilinear_hull(model, face):
    """Enclose a trimmed bilinear face in the hull of its boundary controls.

    Every linear projection of a bilinear patch is affine or has only a
    saddle in the interior. Its extrema on a compact trimmed region occur
    on the boundary. Compose the UV trims with the actual stored carrier.
    """
    surface = face['surface']
    if surface['degreeU'] != 1 or surface['degreeV'] != 1:
        return None
    a,b,c,d = [[Fraction(x) for x in p] for row in surface['controlPoints'] for p in row]
    result = []
    for wire in [face['outer'],*face['holes']]:
        loop = model['loops'][wire]['coedges']
        if not loop or any(c['pcurve']['controlPoints'][-1] != q['pcurve']['controlPoints'][0]
                           for c,q in zip(loop,loop[1:]+loop[:1])):
            return None
        for coedge in loop:
            curve = coedge['pcurve']
            net = curve['controlPoints']
            n = len(net)-1
            knots = curve['knots']
            if (curve['degree'] != n or n < 1 or curve['periodic']
                    or knots != [knots[0]]*(n+1)+[knots[-1]]*(n+1)
                    or not knots[0] < knots[-1] or any(w != 1 for w in curve['weights'])):
                return None
            uv = [[Fraction(x) for x in point] for point in net]
            for k in range(2*n+1):
                u = v = product = Fraction(0)
                for i in range(max(0,k-n),min(k,n)+1):
                    j = k-i
                    weight = Fraction(math.comb(n,i)*math.comb(n,j),math.comb(2*n,k))
                    u += weight*uv[i][0]
                    v += weight*uv[j][1]
                    product += weight*uv[i][0]*uv[j][1]
                result.append([a[h]+(c[h]-a[h])*u+(b[h]-a[h])*v
                               +(d[h]-b[h]-c[h]+a[h])*product for h in range(3)])
    return result or None


def check_trim_control():
    corners = [(0,0),(1,0),(0,1)]
    curves = [dict(pcurve=dict(controlPoints=[p,q], knots=[0,0,1,1], degree=1,
                               weights=[1,1],periodic=False))
              for p,q in zip(corners,corners[1:]+corners[:1])]
    model = dict(loops=[dict(coedges=curves)])
    face = dict(outer=0,holes=[],surface=dict(degreeU=1,degreeV=1,
                controlPoints=[[[0,0,0],[0,1,0]],[[1,0,0],[1,1,1]]]))
    # For z=u*v the sloping trim u=t,v=1-t lifts to z=t*(1-t).
    # Its Bernstein middle height is 1/2, whereas the missing corner has z=1.
    controls = trimmed_bilinear_hull(model, face)
    if [max(p[k] for p in controls) for k in range(3)] != [1,1,Fraction(1,2)]:
        raise ValueError('Bilinear trim control failed')


def bisector(x,y,scale):
    vec = [a+scale*b for a,b in zip(x,y)]
    length = math.hypot(*vec)
    return tuple(round(65536*v/length) for v in vec) if length else (0,0,0)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('directory',type=Path)
    args = parser.parse_args()
    check_trim_control()
    raw = gzip.decompress((args.directory/'corner-8.json.gz').read_bytes())
    model = json.loads(raw)
    wall_bytes = gzip.decompress((args.directory/'wall.json.gz').read_bytes())
    wall = json.loads(wall_bytes)
    receipt = json.loads((args.directory/'report.json').read_text())
    if receipt['nativeModelSha256'] != hashlib.sha256(raw).hexdigest():
        raise ValueError('Native fixture digest mismatch')
    reference = dict(surface=dict(controlPoints=[[[0,0,0],[0,1,0]],[[1,0,0],[1,1,0]]],
                                  degreeU=1,degreeV=1,knotsU=[0,0,1,1],knotsV=[0,0,1,1],
                                  weights=[[1,1],[1,1]],periodicU=False,periodicV=False))
    up, down = (normal_field(reference,reverse) for reverse in [False,True])
    if not sign_proven(up,(0,0,1)) or sign_proven(down,(0,0,1)) or sign_proven(up,(1,0,0)):
        raise ValueError('Plane orientation control failed')
    uses = model['shells'][0]['faces']
    if len(model['shells']) != 1 or len(uses) != 48 or {u['face'] for u in uses} != set(range(48)):
        raise ValueError('Expected one oriented 48-face fixture shell')
    if not wall['enumerationComplete'] or {tuple(p['faces']) for p in wall['pairs']} != set(itertools.combinations_with_replacement(range(48),2)):
        raise ValueError('Incomplete native wall pair inventory')
    from functools import lru_cache
    fields = {u['face']: normal_field(model['faces'][u['face']],u['reversed']) for u in uses}
    centers = {i:unit_center(field) for i,field in fields.items()}

    @lru_cache(None)
    def proved(i,d):
        return sign_proven(fields[i],d)

    cones = {i:{d for axis in axes for d in [axis,tuple(-x for x in axis)] if proved(i,d)}
             for i in fields}
    nets = {i:[[Fraction(x) for x in point] for row in face['surface']['controlPoints'] for point in row]
            for i,face in enumerate(model['faces'])}

    trims = {i:trimmed_bilinear_hull(model,f) for i,f in enumerate(model['faces'])}

    @lru_cache(None)
    def support(i,d):
        values = [sum(a*x for a,x in zip(d,p)) for p in nets[i]]
        lo, hi = min(values), max(values)
        if trims[i]:
            bounds = [sum(a*x for a,x in zip(d,p)) for p in trims[i]]
            lo,hi = max(lo,min(bounds)), min(hi,max(bounds))
        return lo,hi

    # Find an additional separating direction. Floating point proposes the
    # direction; exact support intervals below determine its certified gap.
    import numpy as np
    points = {i:np.asarray(trims[i] or net,dtype=float) for i,net in nets.items()}

    def closest_direction(a,b):
        left,right = points[a],points[b]
        current = left.mean(axis=0)-right.mean(axis=0)
        for _ in range(128):
            vertex = left[(left@current).argmin()]-right[(right@current).argmax()]
            delta = vertex-current
            squared = delta@delta
            if squared == 0:
                break
            step = min(1.,max(0.,-(delta@current)/squared))
            if step <= 1e-12:
                break
            current += step*delta
        length = math.hypot(*current)
        return tuple(round(2**24*x/length) for x in current) if length else None

    def split_curve(row):
        left, right = [row[0]], [row[-1]]
        while len(row) > 1:
            row = [[(a+b)/2 for a,b in zip(p,q)] for p,q in zip(row,row[1:])]
            left.append(row[0])
            right.append(row[-1])
        return left, right[::-1]

    @lru_cache(None)
    def subchart(face,path):
        if not path:
            s = model['faces'][face]['surface']
            return [[list(map(Fraction,p)) for p in row] for row in s['controlPoints']]
        net = subchart(face,path[:-1])
        split_u = len(path)%2 == 1
        rows = list(zip(*net)) if split_u else net
        part = [split_curve(row)[int(path[-1])] for row in rows]
        return list(zip(*part)) if split_u else part

    @lru_cache(None)
    def local_field(face,path):
        s = dict(model['faces'][face]['surface'],controlPoints=subchart(face,path))
        return normal_field({'surface':s},next(u['reversed'] for u in uses if u['face']==face))

    search_target = max(p['lengthMm'] for p in receipt['independentChords']['samples'])

    def refine_pair(f,g,path,base,axis):
        field = local_field(g,path)
        fc,gc = centers[f],unit_center(field)
        for scale in (1.,0.5,2.):
            d = bisector(fc,gc,scale)
            if any(d) and proved(f,d) and sign_proven(field,d):
                return None
        bound = base
        controls = [p for row in subchart(g,path) for p in row]
        for d in {axis,tuple(round(2**24*v) for v in fc)}:
            al,ah = support(f,d)
            values = [sum(a*x for a,x in zip(d,p)) for p in controls]
            gap = max(al-max(values),min(values)-ah,0)
            sq = Fraction(gap**2,sum(x*x for x in d))
            val = math.sqrt(float(sq))
            while Fraction(val)**2 > sq:
                val = math.nextafter(val,0.)
            bound = max(bound,val)
        if bound >= search_target or len(path)>=12:
            return bound
        children = [refine_pair(f,g,path+i,bound,axis) for i in '01']
        return min((v for v in children if v is not None),default=None)

    excluded, separated, remaining = [], [], []
    all_pair_bounds = []
    global_lower = math.inf
    limiting = None
    for pair in wall['pairs']:
        native = pair['lowerMm']
        a,b = pair['faces']
        common = cones[a] & cones[b]
        if not common:
            for scale in (1.,0.5,2.):
                direction = bisector(centers[a],centers[b],scale)
                if any(direction) and proved(a,direction) and proved(b,direction):
                    common = {direction}
                    break
        if common:
            all_pair_bounds.append(dict(faces=[a,b],commonDirection=min(common)))
            if native == 0:
                excluded.append(dict(faces=[a,b],direction=min(common)))
            continue
        best_sq = Fraction(0)
        best_dir = None
        station_axes = [tuple(round(2**24*x) for x in centers[i]) for i in (a,b)]
        proposed = closest_direction(a,b)
        if proposed:
            station_axes.append(proposed)
        for d in axes + station_axes:
            al,ah = support(a,d)
            bl,bh = support(b,d)
            gap = max(al-bh,bl-ah,0)
            sq = Fraction(gap**2,sum(x*x for x in d))
            if sq > best_sq:
                best_sq = sq
                best_dir = d
        lower = math.sqrt(float(best_sq))
        while Fraction(lower)**2 > best_sq:
            lower = math.nextafter(lower,0.)
        refined = lower < search_target and best_dir is not None and a < 16 <= b
        if refined:
            lower = refine_pair(a,b,'',lower,best_dir)
            if lower is None:
                all_pair_bounds.append(dict(faces=[a,b],subchartNormalsExcluded=True))
                if native == 0:
                    excluded.append(dict(faces=[a,b],subchartNormalsExcluded=True))
                continue
        all_pair_bounds.append(dict(faces=[a,b],separatingDirection=best_dir,lowerMm=lower,
                                    subchartRefinement=refined))
        if native == 0:
            if lower > 0:
                separated.append(dict(faces=[a,b],direction=best_dir,lowerMm=lower))
            else:
                remaining.append([a,b])
        if lower < global_lower:
            global_lower, limiting = lower, [a,b]
    # The native squared-sine limit is 1e-6. Opposing endpoint normals
    # must have a sum of norm <= 2 sin(alpha). A common signed direction
    # yields a unit-direction projection strictly greater than 0.002, since
    # the integer multiplier in each sign proof exceeds the direction length.
    print(json.dumps(dict(nativeModelSha256=hashlib.sha256(raw).hexdigest(),
                          wallReportSha256=hashlib.sha256(wall_bytes).hexdigest(),
                          maxSineSquared=1e-6, scope='regular opposing-normal material chords under declared shell orientations',
                          directionsByFace={i:sorted(d) for i,d in cones.items()},
                          excluded=excluded,separated=separated,remainingZeroPairs=remaining,
                          orientedBoundaryLowerMm=global_lower,limitingPair=limiting,
                          pairCertificates=all_pair_bounds, minimumProven=False),indent=2))


if __name__ == '__main__':
    main()
