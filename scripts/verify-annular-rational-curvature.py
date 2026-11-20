"""Exact interval curvature bound for tensor-product quarter-annular B-reps."""
import argparse
from hashlib import sha256
import json
from fractions import Fraction as Q
from pathlib import Path

def derivative(poles):
    return [tuple((b-a)*(len(poles)-1) for a,b in zip(x,y)) for x,y in zip(poles,poles[1:])]

def bisect(poles):
    left,right = [poles[0]],[poles[-1]]
    while len(poles)>1:
        poles=[tuple((a+b)/2 for a,b in zip(x,y)) for x,y in zip(poles,poles[1:])]
        left.append(poles[0])
        right.append(poles[-1])
    return left,right[::-1]

def interval(poles,k):
    return min(p[k] for p in poles),max(p[k] for p in poles)

def abs_min(i):
    return 0 if i[0]<=0<=i[1] else min(map(abs,i))

def mul(a,b):
    values=[x*y for x in a for y in b]
    return min(values),max(values)

def bounded(d1,d2,meridian_limit,depth=0):
    x,y=[interval(d1,k) for k in range(2)]
    xx,yy=[interval(d2,k) for k in range(2)]
    positive,negative=mul(x,yy),mul(y,xx)
    numerator=max(abs(positive[0]-negative[1]),abs(positive[1]-negative[0]))
    speed_squared=abs_min(x)**2+abs_min(y)**2
    if speed_squared>0 and numerator**2<=meridian_limit**2*speed_squared**3:
        return 1
    if depth==20:
        raise ValueError('continuous meridian limit unproved')
    return sum(bounded(p,q,meridian_limit,depth+1) for p,q in zip(bisect(d1),bisect(d2)))


def angular_error(w):
    # q(s)^2 = 1 + (4w^2-2) P(s)/W(s)^2. On [0,1], P=s^2(1-s)^2
    # has derivative bounds (1,4,12). W has W>=1/2, |W'|<=2, |W''|<=4.
    assert Q(1,2) <= w <= 1
    delta = abs(4*w*w-2)
    q_min = Q(99,100)
    assert 1-4*delta >= q_min*q_min
    q_s = 48*delta/(2*q_min)
    q_ss = (752*delta+2*q_s*q_s)/(2*q_min)
    # For planar numerator N, theta' = det(N,N')/|N|^2.
    # det(N,N')>=1, |N|^2<=2. Also |N|^2>=q_min^2/4,
    # |det(N,N')|<=4, |det(N,N'')|<=8, |(|N|^2)'|<=8.
    den = q_min*q_min/4
    theta_ss = 8/den + 32/(den*den)
    return max(4*delta/(1+q_min), 2*q_s, 4*q_ss+8*theta_ss*q_s)

def face_bound(surface,meridian_limit):
    # Recognize the actual saved product, including all poles and weights.
    assert surface['degreeU']==2 and surface['knotsU']==[0]*3+[1]*3
    assert not surface.get('periodicU',False) and not surface.get('periodicV',False)
    degree = surface['degreeV']
    assert degree in (1,5)
    assert surface['knotsV']==[0]*(degree+1)+[1]*(degree+1)
    first, middle, last = surface['controlPoints']
    assert len(first)==len(middle)==len(last)==degree+1
    w = Q(surface['weights'][1][0])
    assert surface['weights'] == [[1]*(degree+1), [float(w)]*(degree+1), [1]*(degree+1)]
    axis = next(k for k in (0,1) if first[0][k]!=0)
    signs = [1 if first[0][axis]>0 else -1, 1 if last[0][1-axis]>0 else -1]
    poles = []
    for a,b,c in zip(first,middle,last):
        r = signs[0]*Q(a[axis])
        assert r>0 and a[1-axis]==c[axis]==0
        assert r==signs[1]*Q(c[1-axis]) and a[2]==b[2]==c[2]
        assert b[axis]==a[axis] and b[1-axis]==c[1-axis]
        poles.append((r,Q(a[2])))
    d1 = derivative(poles)
    if degree==1:
        assert any(d1[0])
        segments, meridian = 1,Q(0)
    else:
        segments, meridian = bounded(d1,derivative(d1),meridian_limit),meridian_limit
    epsilon = angular_error(w)
    assert epsilon <= Q('0.00000001')
    # In the moving polar frame S=(qR,0,Z). Scale the angular tangent
    # by R and meridian tangent by ideal meridian speed. The induced
    # metric has diagonal >=(1-e)^2 and off-diagonal <=e(1+e).
    metric_lower = (1-epsilon)**2-epsilon*(1+epsilon)
    assert metric_lower>0
    # The mixed derivative is parallel to the angular tangent. The
    # scaled angular normal coefficient is <= (1+4e)/R. For the
    # meridian coefficient the normal is proportional to
    # (Z', -(q_theta/q) Z', -q R'), giving the factor (1+e)/(1-e).
    upper = max((1+4*epsilon)/min(r for r,_ in poles),
                meridian*(1+epsilon)/(1-epsilon))/metric_lower
    return segments, upper

if not __debug__:
    raise SystemExit('Run this verifier with Python assertions enabled')

parser=argparse.ArgumentParser(description=__doc__)
parser.add_argument('model',type=Path)
parser.add_argument('report',type=Path)
parser.add_argument('--meridian-limit',type=Q,default=Q('9.9'),
                    help='Intermediate meridian bound; the full surface limit remains 10 per mm.')
args=parser.parse_args()
if not 0 < args.meridian_limit < 10:
    parser.error('meridian-limit must be strictly between 0 and 10')
payload=args.model.read_bytes()
model=json.loads(payload)
assert len(model['faces'])==32 and len(model['bodies'])==1
result=[]
for i,face in enumerate(model['faces'],1):
    segments,upper=face_bound(face['surface'],args.meridian_limit)
    assert upper<=10
    # Round upwards to 9 decimals in the receipt.
    upper_rounded=-(-upper*10**9//1)/10**9
    result.append({'face':i,'subintervals':segments,'upperPerMm':upper_rounded})
report={'scope':'Continuous principal-curvature bound on full natural supports of the saved rational B-rep; binary64 poles and weights treated exactly',
        'modelSha256':sha256(payload).hexdigest(),
        'upperPerMm':max(f['upperPerMm'] for f in result),'faces':result}
args.report.write_text(json.dumps(report,indent=2)+'\n')
print(report['upperPerMm'])
