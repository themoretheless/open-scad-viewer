"""Bound STEP surface jet discrepancies along the designed affine UV correspondences."""
import json
from fractions import Fraction as Q
from math import comb
from pathlib import Path
import runpy
import sys
import numpy as np
from OCP.BRepAdaptor import BRepAdaptor_Surface
from OCP.TopAbs import TopAbs_FACE
from OCP.TopoDS import TopoDS


def basis(knots,degree,t):
    # Cox-de Boor on the active domain, with the endpoint taken from inside.
    last=knots[-degree-1]
    b=[Q(a<t<=c if t==last else a<=t<c) for a,c in zip(knots,knots[1:])]
    for k in range(1,degree+1):
        b=[(b[i]*(t-knots[i])/(knots[i+k]-knots[i]) if knots[i+k]!=knots[i] else 0)
           +(b[i+1]*(knots[i+k+1]-t)/(knots[i+k+1]-knots[i+1]) if knots[i+k+1]!=knots[i+1] else 0)
           for i in range(len(b)-1)]
    return np.array(b,dtype=object)


def data(surface):
    def axis(n,k,m,d):
        return [Q(k(i)) for i in range(1,n+1) for _ in range(m(i))],d
    assert not surface.IsURational() and not surface.IsVRational()
    return (np.array([[[Q(x) for x in surface.Pole(i,j).Coord()] for j in range(1,surface.NbVPoles()+1)]
                      for i in range(1,surface.NbUPoles()+1)]),
            [axis(surface.NbUKnots(),surface.UKnot,surface.UMultiplicity,surface.UDegree()),
             axis(surface.NbVKnots(),surface.VKnot,surface.VMultiplicity,surface.VDegree())])


def derivative(surface,axis):
    p,axes=surface
    knots,k=axes[axis];q=p.swapaxes(axis,0)
    if k==0:return (p*0,axes)
    q=np.array([k*(b-a)/(knots[i+k+1]-knots[i+1]) if knots[i+k+1]!=knots[i+1] else a*0
                for i,(a,b) in enumerate(zip(q,q[1:]))])
    axes=axes.copy();axes[axis]=(knots[1:-1],k-1)
    return q.swapaxes(axis,0),axes


def evaluate(surface,uv):
    net,axes=surface
    u,v=[basis(knots,k,t) for (knots,k),t in zip(axes,uv)]
    return u@np.array([v@row for row in net])


def controls(values):
    # Newton forward interpolation at i/n, converted exactly to Bernstein form.
    n=len(values)-1;coeff=[np.array([Q(0)]*3) for _ in range(n+1)]
    weights=[Q(1)]
    for k in range(n+1):
        for j,w in enumerate(weights):coeff[j]+=w*values[0]
        values=np.diff(values,axis=0)
        weights=[((weights[j-1]*n if j else 0)-(weights[j]*k if j<len(weights) else 0))/(k+1)
                 for j in range(len(weights)+1)]
    return np.array([sum((coeff[j]*Q(comb(i,j),comb(n,j)) for j in range(i+1))) for i in range(n+1)])


def main(path,source):
    model=runpy.run_path(str(Path(__file__).with_name('verify-double-cut-left-turn-solid.py')))
    faces=[data(BRepAdaptor_Surface(TopoDS.Face(f)).BSpline()) for f in model['members'](model['read'](path),TopAbs_FACE)]
    metrics=json.loads(source.with_suffix('.support-9-40.metrics.json').read_text())
    rails=json.loads(source.with_suffix('.corner-eight-support-rails.json').read_text())['rails']
    charts=[]
    for side,face in enumerate(metrics['faces']):
        rail=next(r for r in rails if r['face']==face)
        charts.append(dict(face=face, center=metrics['railUvStarts'][side], delta=metrics['railUvDirections'][side],
                           step=[Q(b)-Q(a) for a,b in zip(*rail['uvEnds'])],
                           speed=metrics['parameters'][side], acceleration=metrics['parameters'][side+2]))
    reports=bound_contacts([faces[0],faces[2]],faces[1],charts)
    path.with_suffix('.whole-rail-jets.json').write_text(json.dumps(reports,indent=2)+'\n')
    print(reports)


def bound_contacts(supports,collar,charts):
    reports=[]
    for side,(support,chart) in enumerate(zip(supports,charts,strict=True)):
        center,delta,step=[np.array(list(map(Q,chart[key]))) for key in ('center','delta','step')]
        # Each rail lies within one knot cell, so total degree bounds the composition.
        for c,d,(knots,_) in zip(center,delta,support[1]):
            lo,hi=sorted((c-d/2,c+d/2))
            assert knots[0]<=lo<=hi<=knots[-1] and not any(lo<k<hi for k in knots)
        h=Q(chart['speed']);f=Q(chart['acceleration'])
        u,v=[derivative(support,k) for k in (0,1)]
        uu,uv,vv=derivative(u,0),derivative(u,1),derivative(v,1)
        du=derivative(collar,0);duu=derivative(du,0)
        n=max(sum(deg for _,deg in support[1]),collar[1][1][1])
        rows=[]
        chart_determinant=h*(step[0]*delta[1]-step[1]*delta[0])
        assert chart_determinant!=0
        for i in range(n+1):
            t=Q(i,n);xy=center+(t-Q(1,2))*delta;ab=[Q(side),t]
            velocity=step[0]*evaluate(u,xy)+step[1]*evaluate(v,xy)
            acc=step[0]**2*evaluate(uu,xy)+2*step[0]*step[1]*evaluate(uv,xy)+step[1]**2*evaluate(vv,xy)
            rows.append([evaluate(collar,ab)-evaluate(support,xy),evaluate(du,ab)-h*velocity,
                         evaluate(duu,ab)-h*h*acc-f*velocity])
        p,v,a=[controls(z) for z in np.array(rows).transpose(1,0,2)]
        def bound(z):return float(np.nextafter(float(max(abs(z).flat)),np.inf))
        reports.append(dict(face=chart['face'],chartDeterminant=float(chart_determinant),position=bound(p),du=bound(v),dv=bound(n*np.diff(p,axis=0)),
                            duu=bound(a),duv=bound(n*np.diff(v,axis=0)),dvv=bound(n*(n-1)*np.diff(p,n=2,axis=0))))
    return reports

if __name__=='__main__':main(*map(Path,sys.argv[1:]))
