"""Bound XY separation of the paired trims on the two graph supports of the R1 fixture."""
import argparse
from bisect import bisect_right
from math import comb
from fractions import Fraction as Q
import hashlib
import json
from pathlib import Path


def normalized(knots, degree, count):
    lo,hi = knots[degree],knots[count]
    return [(Q(x)-lo)/(Q(hi)-lo) for x in knots]


def refine(points,knots,p,target):
    points=list(points)
    for t,m in sorted(target.items()):
        for _ in range(m-knots.count(t)):
            k=bisect_right(knots,t)-1
            out=points[:k-p+1]
            for i in range(k-p+1,k-knots.count(t)+1):
                alpha=(t-knots[i])/(knots[i+p]-knots[i])
                out.append(tuple((1-alpha)*a+alpha*b for a,b in zip(points[i-1],points[i])))
            points=out+points[k-knots.count(t):]
            knots=knots[:k+1]+[t]+knots[k+1:]
    return points


def separated_strip_interior(model, side, face, edge, errors):
    """At each interior x, bound the strip strictly outside the retained UV slice."""
    if any(errors):
        return False
    panel=model["faces"][face]
    support=model["faces"][side]
    if support["holes"] or panel["holes"]:
        return False
    s=panel["surface"]
    pts=s["controlPoints"]
    if not all(w==1 for row in s["weights"] for w in row):
        return False
    if any(any(p[0]!=row[0][0] for p in row) for row in pts):
        return False
    xs=[row[0][0] for row in pts]
    if any(a>=b for a,b in zip(xs,xs[1:])):
        return False
    if any(a[1]>=b[1] for row in pts for a,b in zip(row,row[1:])):
        return False
    # Clamped single spans and strictly ordered rows imply x increases with U
    # and y increases with V throughout the closed rectangle.
    for key,degree in (("U",s["degreeU"]),("V",s["degreeV"])):
        knots=s["knots"+key]
        if knots!=[knots[0]]*(degree+1)+[knots[-1]]*(degree+1) or knots[0]>=knots[-1]:
            return False
    pc=next(c["pcurve"] for c in model["loops"][panel["outer"]]["coedges"] if c["edge"]==edge)
    boundary=s["knotsV"][0 if side==0 else -1]
    if any(p[1]!=boundary for p in pc["controlPoints"]):
        return False
    uses=model["loops"][support["outer"]]["coedges"]
    rail=next(c for c in uses if c["edge"]==edge)["pcurve"]
    uvmax=max(p[1] for p in rail["controlPoints"])
    crossings=0
    for c in uses:
        if "trim" in c or not all(w>0 for w in c["pcurve"]["weights"]):
            return False
        if c["edge"]==edge:
            continue
        curve=c["pcurve"]
        points=curve["controlPoints"]
        if max(p[0] for p in points)<=xs[0] or min(p[0] for p in points)>=xs[-1]:
            continue
        # Only the far horizontal trim may also cross the open x slab.
        if not (curve["degree"]==1 and len(points)==2 and points[0][1]==points[1][1]
                and points[0][1]>uvmax and min(p[0] for p in points)<=xs[0]
                and max(p[0] for p in points)>=xs[-1]):
            return False
        crossings+=1
    # Vertical slice parity leaves support material between the two crossings.
    # Lower strip boundary for side 0 (v=-y), upper for side 1 (v=y).
    return crossings==1


def strip_end_contacts(model, side, face, rail):
    """Check the two endpoint slices of a strip with a certified open x slab."""
    f=model["faces"][face]
    support=model["faces"][side]
    s=support["surface"]
    panel=f["surface"]["controlPoints"]
    uses=model["loops"][support["outer"]]["coedges"]
    panel_uses=model["loops"][f["outer"]]["coedges"]
    common={c["edge"] for c in uses} & {c["edge"] for c in panel_uses}
    if len(common)!=2 or rail not in common:
        return None
    end_edge,=common-{rail}
    curve=model["edges"][end_edge]["curve"]
    a,b=curve["controlPoints"][0],curve["controlPoints"][-1]
    # Left slice is an actual straight constant-z segment. Its complete
    # half on the support side shares the same owned edge and endpoints.
    left=panel[0]
    if not all(v[0]==left[0][0] and v[2]==left[0][2] for v in left):
        return None
    x=left[0][0]
    pc=next(c["pcurve"] for c in uses if c["edge"]==end_edge)
    sign=2*side-1
    extreme=left[-1 if side else 0]
    if pc["degree"]!=1 or len(pc["controlPoints"])!=2 or {
        tuple(v) for v in pc["controlPoints"]}!={(x,0),(x,sign*extreme[1])}:
        return None
    if {tuple(a),tuple(b)}!={tuple(extreme),(x,0,left[0][2])}:
        return None
    if not all(v[0]==x and v[2]==a[2] and min(a[1],b[1])<=v[1]<=max(a[1],b[1])
               for v in curve["controlPoints"]) or not all(w>0 for w in curve["weights"]):
        return None
    if [a,b]!=[model["vertices"][i]["point"] for i in model["edges"][end_edge]["vertices"]]:
        return None

    def height(x,v):
        k=s["knotsU"]
        t=(x-k[0])/(k[-1]-k[0])
        return sum(comb(s["degreeU"],i)*t**i*(1-t)**(s["degreeU"]-i)*
                   ((1-v)*row[0][2]+v*row[1][2]) for i,row in enumerate(s["controlPoints"]))
    if s["knotsV"]!=[0,0,1,1] or height(x,0)!=a[2] or height(x,1)!=a[2]:
        return None

    # At the right slice only the far boundary and the joining rail ends
    # may meet the vertical line. Interior B-spline bases cannot reach
    # the endpoint x on a neighboring curve strictly on one side of it.
    end=panel[-1][-1 if side else 0]
    x=end[0]
    for c in uses:
        pc=c["pcurve"]
        pts=pc["controlPoints"]
        if all(p[1]==1 for p in pts):
            continue
        xs=[p[0] for p in pts]
        if min(xs)>x or max(xs)<x:
            continue
        if not (min(xs)==x or max(xs)==x):
            return None
        match=[i for i,z in enumerate(xs) if z==x]
        if len(match)!=1 or match[0] not in (0,len(xs)-1):
            return None
        if pts[match[0]][1]!=sign*end[1]:
            return None
    ids=model["edges"][rail]["vertices"]
    vertex=next((i for i in ids if model["vertices"][i]["point"]==end),None)
    if vertex is None:
        return None
    gap=abs(height(x,sign*end[1])-end[2])
    return dict(leftSharedEdge=end_edge,leftSpatialCoincidence=True,
                rightVertex=vertex,rightHeightGapMm=str(gap),
                rightWithinModelTolerance=gap<=model["toleranceMm"])


def bernstein_product(a,b):
    m,n=len(a)-1,len(b)-1
    return [sum(a[i]*b[k-i]*Q(comb(m,i)*comb(n,k-i),comb(m+n,k))
                for i in range(max(0,k-n),min(k,m)+1)) for k in range(m+n+1)]


def composed_height(rows, t):
    # Polynomial de Casteljau with the rail coordinate as its argument.
    terms=[[row] for row in rows]
    complement=[1-u for u in t]
    while len(terms)>1:
        terms=[[x+y for x,y in zip(bernstein_product(a,complement),bernstein_product(b,t))]
               for a,b in zip(terms,terms[1:])]
    return terms[0]


def rail_height_bound(s,pc,points,weights,world,reversed_world):
    n=len(points)-1
    assert pc["degree"]==world["degree"]==n and len(pc["controlPoints"])==n+1
    assert all(len(set(c["knots"]))==2 and c["weights"]==[1]*(n+1) for c in (pc,world))
    assert weights==[1]*(n+1) and s["knotsV"]==[0,0,1,1]
    poles=world["controlPoints"][::-1] if reversed_world else world["controlPoints"]
    if poles!=points:
        return None  # This separate world-edge bound requires identical stored poles.
    lo,hi=s["knotsU"][0],s["knotsU"][-1]
    t=[(Q(x)-lo)/(hi-lo) for x,_ in pc["controlPoints"]]
    v=[y for _,y in pc["controlPoints"]]
    lower,upper=[composed_height([row[j][2] for row in s["controlPoints"]],t) for j in (0,1)]
    lift=[a+b for a,b in zip(bernstein_product(lower,[1-y for y in v]),bernstein_product(upper,v))]
    elevated=bernstein_product([p[2] for p in points],[1]*(len(lift)-n))
    assert len(elevated)==len(lift)
    return max(abs(a-b) for a,b in zip(lift,elevated))


def transverse_section(panel, support, side, t):
    """Exact graph derivatives at one rail station, with x held fixed."""
    net=panel["controlPoints"]
    assert all(len(set(panel["knots"+k]))==2 for k in "UV")
    assert all(w==1 for row in panel["weights"] for w in row)
    assert all(all(p[0]==row[0][0] for p in row) for row in net)
    def evaluate(values, parameter):
        degree=len(values)-1
        return sum(comb(degree,i)*parameter**i*(1-parameter)**(degree-i)*v
                   for i,v in enumerate(values))
    columns=[[evaluate([row[j][axis] for row in net],t) for axis in range(3)]
             for j in range(len(net[0]))]
    if side:
        columns.reverse()
    a,b,c=columns[:3]
    degree=len(columns)-1
    dy,dz=[degree*(b[i]-a[i]) for i in (1,2)]
    ddy,ddz=[degree*(degree-1)*(c[i]-2*b[i]+a[i]) for i in (1,2)]
    assert dy
    lo,hi=support["knotsU"][0],support["knotsU"][-1]
    x=(a[0]-lo)/(hi-lo)
    assert 0<=x<=1 and support["knotsV"]==[0,0,1,1]
    slope=(2*side-1)*evaluate([r[1][2]-r[0][2] for r in support["controlPoints"]],x)
    # Support height is affine in y. Both section curves use physical y.
    return dict(station=str(t),slopeDifference=str(dz/dy-slope),
                secondDerivativeDifferencePerMm=str((ddz*dy-dz*ddy)/dy**3))


def transverse_bounds(panel, support, side):
    """Bernstein convex-hull bounds on both transverse residuals over the full rail."""
    rows=[row[::-1] if side else row for row in panel["controlPoints"]]
    d=panel["degreeV"]
    def derivatives(axis):
        return ([d*(r[1][axis]-r[0][axis]) for r in rows],
                [d*(d-1)*(r[2][axis]-2*r[1][axis]+r[0][axis]) for r in rows])
    dy,ddy=derivatives(1)
    dz,ddz=derivatives(2)
    assert min(dy)>0 or max(dy)<0
    floor=min(map(abs,dy))
    lo,hi=support["knotsU"][0],support["knotsU"][-1]
    t=[(r[0][0]-lo)/(hi-lo) for r in rows]
    slope=composed_height([(2*side-1)*(r[1][2]-r[0][2]) for r in support["controlPoints"]],t)
    def difference_bound(a,b):
        assert len(a)==len(b)
        return max(abs(x-y) for x,y in zip(a,b))
    first=difference_bound(bernstein_product(dz,[1]*len(slope)),
                           bernstein_product(dy,slope))/floor
    second=difference_bound(bernstein_product(ddz,dy),bernstein_product(dz,ddy))/floor**3
    # For R(x,y) = panel height minus support height, compose R with
    # the panel chart. x depends only on u. Differentiate the two rail
    # residual polynomials before taking absolute bounds to retain cancellation.
    def diff(values):
        return [(len(values)-1)*(b-a) for a,b in zip(values,values[1:])]
    def subtract(a,b):
        if len(a)<len(b):
            a=bernstein_product(a,[1]*(1+len(b)-len(a)))
        if len(b)<len(a):
            b=bernstein_product(b,[1]*(1+len(a)-len(b)))
        return [x-y for x,y in zip(a,b)]
    def upper(values):
        return max(map(abs,values))
    x,y,z=([r[0][axis] for r in rows] for axis in range(3))
    low=composed_height([r[0][2] for r in support["controlPoints"]],t)
    residual=subtract(subtract(z,low),bernstein_product(slope,y))
    residual_v=subtract(dz,bernstein_product(slope,dy))
    xu,yu=diff(x),diff(y)
    if min(xu)<=0:
        raise ValueError("Rail x derivative lacks a positive lower bound")
    rx=(upper(diff(residual))+first*upper(yu))/min(xu)
    rxy=(upper(diff(residual_v))+first*upper(diff(dy))+
         second*upper(yu)*upper(dy))/(min(xu)*floor)
    rxx=(upper(diff(diff(residual)))+rx*upper(diff(xu))+first*upper(diff(yu))+
         2*rxy*upper(xu)*upper(yu)+second*upper(yu)**2)/min(xu)**2
    # For unit projected direction d, signed normal curvature is
    # d'Hd / (sqrt(1+|g|²) * (1+(g.d)²)). Both reciprocal factors
    # are <=1 and Lipschitz in g with constants 1 and 2 respectively.
    # Upward graph normals also have derivative operator norm <=1.
    if not all(0<=v<=1 for v in t) or not all(0<=(2*side-1)*v<=1 for v in y):
        raise ValueError("Rail leaves the support chart used for the Hessian bound")
    span=hi-lo
    height_columns=[[r[j][2] for r in support["controlPoints"]] for j in (0,1)]
    second_x=max(upper(diff(diff(col))) for col in height_columns)/span**2
    mixed=upper(diff([b-a for a,b in zip(*height_columns)]))/span
    support_hessian=second_x+mixed  # symmetric matrix row-sum bound; Hyy=0
    gradient_error=rx+first
    hessian_error=max(rxx+rxy,second+rxy)
    curvature_error=hessian_error+3*support_hessian*gradient_error
    # For J=[I; grad h], the ambient curvature tensor is B H B^T / |(-grad h,1)|,
    # B=(J^+)^T. Its operator norm is <=1 and its differential is <=2|d grad h|.
    # The entry sum bounds the Frobenius norm, including both mixed entries.
    tensor_error=rxx+2*rxy+second+5*(second_x+2*mixed)*gradient_error
    return dict(worldTensorFrobeniusUpperPerMm=str(tensor_error),slopeDifferenceUpper=str(first),secondDerivativeDifferenceUpperPerMm=str(second),
                xSlopeDifferenceUpper=str(rx),xyDerivativeDifferenceUpperPerMm=str(rxy),
                xxDerivativeDifferenceUpperPerMm=str(rxx),
                unitNormalChordUpper=str(gradient_error),
                normalCurvatureDifferenceUpperPerMm=str(curvature_error),
                absoluteNormalCurvatureUpperPerMm=str(support_hessian+hessian_error))


def subdivided_strip_jets(panel,support,side):
    """Cover the whole single-span rail with exact de Casteljau restrictions."""
    from runpy import run_path
    split=run_path(str(Path(__file__).with_name("verify-strip-curvature.py")))["split"]
    stack=[(panel["controlPoints"],0)]
    maxima=[Q(0),Q(0)]
    leaves=0
    while stack:
        rows,depth=stack.pop()
        bounds=transverse_bounds(dict(panel,controlPoints=rows),support,side)
        g=Q(bounds["unitNormalChordUpper"])
        k=Q(bounds["worldTensorFrobeniusUpperPerMm"])
        if depth<4 and (g>Q(1,10**7) or k>Q(1,10**6)):
            stack.extend((net,depth+1) for net in split(rows,0))
            continue
        leaves+=1
        maxima=[max(maxima[0],g),max(maxima[1],k)]
    return dict(leaves=leaves,normalChordUpper=str(maxima[0]),
                worldTensorFrobeniusUpperPerMm=str(maxima[1]),
                within=maxima[0]<=Q(1,10**7) and maxima[1]<=Q(1,10**6))


def common_span_pieces(points,clock,degree,breaks):
    if clock[:degree+1]!=[0]*(degree+1) or clock[-degree-1:]!=[1]*(degree+1):
        raise ValueError("Expected clamped normalized rail")
    target={t:degree for t in breaks[1:-1]}
    poles=refine(points,clock,degree,target)
    refined=sorted(clock+[t for t,n in target.items() for _ in range(max(0,n-clock.count(t)))])
    return [poles[i-degree:i+1] for i in range(degree,len(poles)) if refined[i]<refined[i+1]]


def rational_difference(left, left_clock, p, right, right_clock, q):
    """Align original spans; bound the rational difference before division."""
    breaks=sorted(set(left_clock)|set(right_clock))
    a,b=common_span_pieces(left,left_clock,p,breaks),common_span_pieces(right,right_clock,q,breaks)
    if len(a)!=len(b) or len(a)!=len(breaks)-1:
        raise ValueError("Inconsistent rational rail span partition")
    dimension=len(left[0])-1
    if dimension<1 or any(len(point)!=dimension+1 for point in (*left,*right)):
        raise ValueError("Inconsistent homogeneous point dimension")
    errors=[Q(0)]*dimension
    for l,r in zip(a,b):
        w=[x[-1] for x in l];v=[x[-1] for x in r]
        if min(w)<=0 or min(v)<=0:
            raise ValueError("Nonpositive rail weight")
        denominator=bernstein_product(w,v)
        for d in range(dimension):
            x=bernstein_product([pt[d] for pt in l],v)
            y=bernstein_product([pt[d] for pt in r],w)
            errors[d]=max(errors[d],max(abs(i-j)/k for i,j,k in zip(x,y,denominator)))
    return errors


def isolate_open_roots(coefficients,lo,hi,depth=0):
    signs=[v>0 for v in coefficients if v]
    variations=sum(a!=b for a,b in zip(signs,signs[1:]))
    if not variations:
        return []
    if variations==1 or depth==16:
        return [dict(interval=[str(lo),str(hi)],openRootUpper=variations,
                     exactCount=variations==1)]
    level=coefficients
    left,right=[level[0]],[level[-1]]
    while len(level)>1:
        level=[(a+b)/2 for a,b in zip(level,level[1:])]
        left.append(level[0])
        right.append(level[-1])
    mid=(lo+hi)/2
    roots=isolate_open_roots(left,lo,mid,depth+1)
    if not left[-1]:
        roots.append(dict(point=str(mid)))
    return roots+isolate_open_roots(right[::-1],mid,hi,depth+1)


def lifted_height_report(panel, clock, degree, pc, uv_clock, support):
    """Full-span height mismatch in the common oriented rail parameter."""
    q=pc["degree"]
    breaks=sorted(set(clock)|set(uv_clock))
    uv=[(x*w,y*w,w) for (x,y),w in zip(pc["controlPoints"],pc["weights"])]
    lo,hi=support["knotsU"][0],support["knotsU"][-1]
    assert support["knotsV"]==[0,0,1,1]
    bound=Q(0)
    spans=[]
    for xyz,chart in zip(common_span_pieces(panel,clock,degree,breaks),common_span_pieces(uv,uv_clock,q,breaks),strict=True):
        x,y,w=zip(*chart)
        t=[Q(u-lo*h)/(hi-lo) for u,h in zip(x,w)]
        ct=[h-u for h,u in zip(w,t)]
        def blend(a,b):
            return [i+j for i,j in zip(bernstein_product(a,ct),bernstein_product(b,t))]
        # Homogeneous de Casteljau: each x-level contributes one power of W.
        w0,w1=support["weights"][0]
        net=[[row[0][2]*w0*(w[k]-y[k])+row[1][2]*w1*y[k]
              for k in range(len(w))] for row in support["controlPoints"]]
        den=[w0*(weight-v)+w1*v for weight,v in zip(w,y,strict=True)]
        while len(net)>1:
            net=[blend(a,b) for a,b in zip(net,net[1:])]
            den=bernstein_product(den,w)
        z,v=zip(*xyz)
        lhs=bernstein_product(z,den);rhs=bernstein_product(net[0],v)
        weights=bernstein_product(v,den)
        if min(weights)<=0:
            raise ValueError("Height comparison needs positive weights")
        residual=[a-b for a,b in zip(lhs,rhs,strict=True)]
        bound=max(bound,max(abs(delta)/h for delta,h in zip(residual,weights,strict=True)))
        # The positive denominator preserves signs. Bernstein sign variations
        # bound open-interval roots, counted with multiplicity.
        signs=[1 if v>0 else -1 for v in residual if v]
        variations=sum(a!=b for a,b in zip(signs,signs[1:]))
        index=len(spans)
        spans.append(dict(interval=list(map(str,breaks[index:index+2])),
                          identicallyZero=not signs,
                          openRootIntervals=isolate_open_roots(residual,*breaks[index:index+2]) if signs else None,
                          openRootUpper=variations if signs else None,
                          leftZero=residual[0]==0,rightZero=residual[-1]==0))
    return bound,spans


def projected_rail_errors(points, clock, degree, pc, uv_clock, sign, row_weights):
    """Map V to signed w1*V/(w0*(1-V)+w1*V) before comparing XY."""
    q=pc["degree"]
    breaks=sorted(set(clock)|set(uv_clock))
    chart=[(u*w,v*w,w) for (u,v),w in zip(pc["controlPoints"],pc["weights"],strict=True)]
    errors=[Q(0),Q(0)]
    for panel,uv in zip(common_span_pieces(points,clock,degree,breaks),
                        common_span_pieces(chart,uv_clock,q,breaks),strict=True):
        u,v,w=zip(*uv)
        w0,w1=row_weights
        d=[w0*(weight-y)+w1*y for y,weight in zip(v,w,strict=True)]
        projected=list(zip(bernstein_product(u,d),bernstein_product([sign*w1*y for y in v],w),
                           bernstein_product(w,d),strict=True))
        bounds=rational_difference(panel,[0]*(degree+1)+[1]*(degree+1),degree,
                                   projected,[0]*(2*q+1)+[1]*(2*q+1),2*q)
        errors=[max(a,b) for a,b in zip(errors,bounds,strict=True)]
    return errors


def interior_contact_tube(model, side, face, edge, fixed, front, errors, rail_error):
    """Bound all possible contacts by the rail tube and exact terminal segments."""
    support=model["faces"][side]
    if support["holes"]:
        return None
    uses=model["loops"][support["outer"]]["coedges"]
    if any(c.get("trim") is not None or "interval" in c for c in uses): return None
    chain=[c["pcurve"] for c in uses[1:-6]]
    if not chain or edge not in {c["edge"] for c in uses[1:-6]}:
        return None
    first=chain[0]["controlPoints"][0]
    last=chain[-1]["controlPoints"][-1]
    lo,hi=first[0],last[0]
    surface=support["surface"]
    xmin,xmax=surface["knotsU"][0],surface["knotsU"][-1]
    if not xmin<lo<hi<xmax or surface["knotsV"]!=[0,0,1,1]: return None
    corners=[first,[lo,0],[xmin,0],[xmin,1],[xmax,1],[xmax,0],[hi,0],last]
    # Traverse the remainder backwards from the start of the trim graph.
    for co,a,b in zip([uses[0],*reversed(uses[-6:])],corners,corners[1:]):
        pc=co["pcurve"]
        points=pc["controlPoints"]
        if points[-1]!=a or points[0]!=b or pc["periodic"] or min(pc["weights"])<=0: return None
        if not all(all(min(x,y)<=z<=max(x,y) for x,y,z in zip(a,b,p)) for p in points): return None
        if not (a[0]==b[0] or a[1]==b[1]): return None
    lip=Q(0)
    previous=first
    for pc in chain:
        pts=pc["controlPoints"]; d=pc["degree"]; knots=pc["knots"]
        if (pc["periodic"] or min(pc["weights"])<=0 or pts[0]!=previous
            or knots[:d+1]!=[knots[0]]*(d+1) or knots[-d-1:]!=[knots[-1]]*(d+1)
            or any(knots.count(k)>d for k in set(knots[1:-1])-{knots[0],knots[-1]})
            or not all(0<p[1]<1 for p in pts)): return None
        previous=pts[-1]
        for a,b in zip(pts,pts[1:]):
            if b[0]<=a[0]: return None
            lip=max(lip,abs(b[1]-a[1])/(b[0]-a[0]))
    w0,w1=surface["weights"][0]
    lip*=Q(max(w0,w1))/min(w0,w1)
    panel=model["faces"][face]["surface"]
    rows=panel["controlPoints"]; weights=panel["weights"]
    if any(panel["periodic"+k] or surface["periodic"+k] for k in "UV"): return None
    if fixed==1: rows=list(zip(*rows)); weights=list(zip(*weights))
    if not all(list(w)==list(weights[0]) and min(w)>0 for w in weights): return None
    sign=2*side-1
    if not all(lo<=p[0]<=hi for row in rows for p in row): return None
    ends=[]
    panel_uses=model["loops"][model["faces"][face]["outer"]]["coedges"]
    if any(c.get("trim") is not None for c in panel_uses): return None
    for x in [lo,hi]:
        poles=[p for row in rows for p in row if p[0]==x]
        if not poles: continue
        # Positive rational basis: a point at an extremal x is in the
        # convex hull of just those poles. The support has signed y >= 0.
        z=poles[0][2]; ymax=max(sign*p[1] for p in poles)
        if any(p[2]!=z for p in poles) or ymax<=0: return None
        ids={c["edge"] for c in uses} & {c["edge"] for c in panel_uses}
        candidates=[]
        for candidate in ids-{edge}:
            curve=model["edges"][candidate]["curve"]
            if (curve["degree"]==1 and len(curve["controlPoints"])==2
                and min(curve["weights"])>0 and not curve["periodic"]
                and len(set(curve["knots"]))==2
                and {tuple(p) for p in curve["controlPoints"]}=={(x,0,z),(x,sign*ymax,z)}):
                candidates.append(candidate)
        if len(candidates)!=1: return None
        ends.extend(candidates)
    margins=[]; excursions=[]
    for i,row in enumerate(rows):
        if i==front%len(rows): continue
        for a,b in zip(rows[front],row,strict=True):
            margins.append(sign*(a[1]-b[1])-lip*abs(a[0]-b[0]))
            excursions.append(sum(abs(x-y) for x,y in zip(a,b)))
    margin=min(margins)
    if margin<=0: return None
    # With identical running-direction weights the transverse blend is convex
    # relative to the same rail station. A contact requires this blend's
    # off-rail mass times margin to fit inside the projected rail error.
    upper=rail_error+max(excursions)*(errors[1]+lip*errors[0])/margin
    return dict(ownedEdges=[edge,*ends],upperMm=str(upper),withinTolerance=upper<=model["toleranceMm"])


def inspect(m):
    def uses(face):
        f=m["faces"][face]
        return {c["edge"]:c for w in [f["outer"],*f["holes"]] for c in m["loops"][w]["coedges"]}
    reports=[]
    for side,sign in [(0,-1),(1,1)]:
        support=m["faces"][side]["surface"]
        # Verify the actual affine XY map, including the original knot domains.
        for axis,k in enumerate("UV"):
            degree=support["degree"+k]
            knots=support["knots"+k]
            assert degree>0 and knots==[knots[0]]*(degree+1)+[knots[-1]]*(degree+1) and knots[0]<knots[-1]
            for i,row in enumerate(support["controlPoints"]):
                for j,p in enumerate(row):
                    t=Q((i,j)[axis],degree)
                    assert p[axis]==(1,sign)[axis]*(knots[0]+t*(knots[-1]-knots[0]))
                    assert support["weights"][i]==support["weights"][0] and support["weights"][i][j]>0
        original=uses(side)
        for face in range(7,12):
            surface=m["faces"][face]["surface"]
            panel=uses(face)
            for edge in sorted(original.keys() & panel.keys()):
                first,last=panel[edge]["pcurve"]["controlPoints"]
                assert panel[edge]["pcurve"]["degree"]==1 and panel[edge]["pcurve"]["weights"]==[1,1]
                fixed=0 if first[0]==last[0] else 1
                assert first[fixed]==last[fixed]
                varying=1-fixed
                k="UV"[fixed]
                boundary=surface["knots"+k]
                assert first[fixed] in (boundary[0],boundary[-1])
                idx=0 if first[fixed]==boundary[0] else -1
                k="UV"[varying]
                degree=surface["degree"+k]
                knots=surface["knots"+k]
                if sorted([first[varying],last[varying]])!=[knots[0],knots[-1]]:
                    continue  # Transverse half-rims are separate from the longitudinal rail.
                pts=surface["controlPoints"]; weights=surface["weights"]
                pts=pts[idx] if fixed==0 else [row[idx] for row in pts]
                weights=weights[idx] if fixed==0 else [row[idx] for row in weights]
                pc=original[edge]["pcurve"]
                reverse=(last[varying]<first[varying]) ^ (original[edge]["reversed"]!=panel[edge]["reversed"])
                clock=normalized(knots,degree,len(pts))
                if reverse:
                    pts,weights=pts[::-1],weights[::-1]
                    clock=[1-t for t in reversed(clock)]
                uv_clock=normalized(pc["knots"],pc["degree"],len(pc["controlPoints"]))
                projected=[(x*w,y*w,w) for (x,y,_),w in zip(pts,weights,strict=True)]
                row_weights=support["weights"][0]
                affine=row_weights[0]==row_weights[1]
                errors=projected_rail_errors(projected,clock,degree,pc,uv_clock,sign,row_weights)
                height,height_spans=lifted_height_report([(p[2]*w,w) for p,w in zip(pts,weights)],clock,degree,pc,uv_clock,support)
                world=m["edges"][edge]["curve"]
                world_points=[tuple(coord*w for coord in point)+(w,) for point,w in
                              zip(world["controlPoints"],world["weights"],strict=True)]
                world_clock=normalized(world["knots"],world["degree"],len(world_points))
                if original[edge]["reversed"]:
                    world_points.reverse()
                    world_clock=[1-t for t in reversed(world_clock)]
                rail_errors=rational_difference(
                    [tuple(coord*w for coord in point)+(w,) for point,w in zip(pts,weights,strict=True)],
                    clock,degree,world_points,world_clock,world["degree"])
                strip_to_edge=sum(rail_errors)
                support_to_edge=strip_to_edge+height+sum(errors)
                separated=affine and separated_strip_interior(m,side,face,edge,errors)
                gap=rail_height_bound(support,pc,pts,weights,m["edges"][edge]["curve"],
                                      original[edge]["reversed"]) if separated else None
                tube=interior_contact_tube(m,side,face,edge,fixed,idx,errors,strip_to_edge)
                reports.append(dict(closedPanelContactTube=tube,heightResidualSpans=height_spans,stripToOwnedEdgeUpperMm=str(strip_to_edge),
                    supportToOwnedEdgeUpperMm=str(support_to_edge),
                    bothUsesWithinTolerance=support_to_edge<=m["toleranceMm"],heightDifferenceUpperMm=str(height),spatialDifferenceUpperMm=str(height+sum(errors)),railDistanceUpperMm=None if gap is None else str(gap),
                    railWithinTolerance=None if gap is None else gap<=m["toleranceMm"],faces=[side,face],edge=edge,upperXYMm=list(map(str,errors)),exact=not any(errors),
                    projectedInteriorsDisjoint=separated,
                    fullWorldJetCover=subdivided_strip_jets(surface,support,side) if separated else None,
                    fullTransverseBounds=transverse_bounds(surface,support,side) if separated else None,
                    midpointTransverseSection=transverse_section(surface,support,side,Q(1,2)) if separated else None,
                    endSlices=strip_end_contacts(m,side,face,edge) if separated else None))
    assert len(reports)==10
    return reports


if __name__=="__main__":
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("model",type=Path)
    if not __debug__:
        parser.error("Geometric input assertions must be enabled")
    raw=parser.parse_args().model.read_bytes()
    print(json.dumps(dict(modelSha256=hashlib.sha256(raw).hexdigest(),
        rails=inspect(json.loads(raw,parse_float=lambda s:Q(float(s))))),indent=2))
