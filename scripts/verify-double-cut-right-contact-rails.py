"""Construct axial contact rails on the sheared tetrahedron's opposite face."""
import json
import sys
from fractions import Fraction
from math import comb
from pathlib import Path
import runpy

from OCP.BRepAlgoAPI import BRepAlgoAPI_Common
from OCP.BRepBuilderAPI import BRepBuilderAPI_MakeEdge
from OCP.Geom import Geom_BezierCurve
from OCP.TopAbs import TopAbs_FACE
from OCP.collections import Array1_gp_Pnt
from OCP.gp import gp_Pnt

helpers = runpy.run_path(str(Path(__file__).with_name('measure-double-cut-right-boundaries.py')))


def product(a,b):
    m,n = len(a)-1,len(b)-1
    return [sum(a[i]*b[k-i]*Fraction(comb(m,i)*comb(n,k-i),comb(m+n,k))
                for i in range(max(0,k-n),min(m,k)+1)) for k in range(m+n+1)]


def edge(points):
    poles=Array1_gp_Pnt(1,len(points))
    for i,p in enumerate(points,1):
        poles.SetValue(i,gp_Pnt(*p))
    return BRepBuilderAPI_MakeEdge(Geom_BezierCurve(poles)).Edge()


def main(directory):
    model=helpers['model']
    faces=list(model['members'](model['read'](directory/'left-g2-turn-solid.step'),TopAbs_FACE))
    report=[]
    for side,name in enumerate(('right-g2-side-0-expanded','right-g2-side-1')):
        surface=json.loads((directory/(name+'.surface.json')).read_text())
        assert surface['weights']==[[1]*6 for _ in range(6)]
        xyz=[[Fraction(p[k]) for p in surface['controlPoints'][-1]] for k in range(3)]
        # Project along +y or +z to x+y+z-x²/4=1. Bernstein products
        # give the whole rail, including the quadratic shear term.
        x,y,z=[product(c,[1]*6) for c in xyz]
        square=product(xyz[0],xyz[0])
        travel=[1-a-b-c+s/4 for a,b,c,s in zip(x,y,z,square)]
        assert min(travel)>-Fraction(1,10**12)
        target=[list(p) for p in zip(x,y,z)]
        for p,t in zip(target,travel):
            p[side+1]+=t
        points=[[float(c) for c in p] for p in target]
        rail=edge(points)
        length=helpers['length'](rail)
        matches=[]
        for i,face in enumerate(faces):
            cut=BRepAlgoAPI_Common(rail,face)
            assert cut.IsDone()
            overlap=helpers['length'](cut.Shape())
            if abs(overlap-length)<1e-7:
                matches.append(i)
        assert len(matches)==1 and length>0, (side,length,matches)
        report.append(dict(sourcePanel=name,projectionAxis=['y','z'][side],face=matches[0],
                           lengthMm=length,travelUpperMm=float(max(travel)),controlPointsMm=points))
    assert report[0]['face']==report[1]['face']
    (directory/'right-g2-contact-rails.json').write_text(json.dumps(report,indent=2)+'\n')
    print([(r['face'],r['lengthMm'],r['travelUpperMm']) for r in report])


if __name__=='__main__':
    main(Path(sys.argv[1]))
