from pathlib import Path
import numpy as np,json,runpy
from OCP.BOPAlgo import BOPAlgo_Splitter
from OCP.BRepBuilderAPI import BRepBuilderAPI_Sewing,BRepBuilderAPI_MakeFace
from OCP.BRepCheck import BRepCheck_Analyzer
from OCP.TopAbs import TopAbs_SOLID,TopAbs_FACE
from OCP.STEPControl import STEPControl_Writer,STEPControl_AsIs
from OCP.IFSelect import IFSelect_RetDone
g=runpy.run_path('scripts/verify-double-cut-left-turn-solid.py')
bezier=runpy.run_path('scripts/verify-double-cut-transition-shell.py')['bezier']
d=Path('docs/qualification/spatial-cubic-rim-2026-11-26')
sew=BRepBuilderAPI_Sewing(1e-7)
for name in ['right-g2-turn','right-g2-side-0-expanded','right-g2-side-1','right-tangent-0','right-tangent-1']:
 s=json.loads((d/(name+'.surface.json')).read_text());sew.Add(BRepBuilderAPI_MakeFace(bezier(s),1e-7).Face())
 if 'tangent' not in name:continue
 side=int(name[-1]);p=np.array(s['controlPoints']);a=p[:,0];w=.35;b=-w*10*(p[:,1]-a);c=w*w*45*(p[:,2]-2*p[:,1]+a)
 shift=(1 if side==0 else -1)*np.array([0,.08,-.08])
 net=np.stack([a,a+b/3,a+2*b/3+c/3,a+b+c+shift],axis=1)
 s.update(controlPoints=net.tolist(),weights=np.ones(net.shape[:2]).tolist(),degreeV=3,knotsV=[0]*4+[1]*4)
 sew.Add(BRepBuilderAPI_MakeFace(bezier(s),1e-7).Face())
sew.Perform()
src=g['read'](d/'left-g2-turn-solid.step')
split=BOPAlgo_Splitter();split.SetNonDestructive(True);split.AddArgument(src);split.AddTool(sew.SewedShape());split.Perform()
solids=list(g['members'](split.Shape(),TopAbs_SOLID))
print('shell',sew.NbFreeEdges(),sew.NbMultipleEdges(),'split',split.HasErrors(),split.HasWarnings(),[(g['volume'](s),BRepCheck_Analyzer(s).IsValid(),len(list(g['members'](s,TopAbs_FACE)))) for s in solids])
from OCP.BRepClass3d import BRepClass3d_SolidClassifier
from OCP.gp import gp_Pnt
from OCP.TopAbs import TopAbs_IN
assert len(solids)==2 and not split.HasErrors() and not split.HasWarnings()
kept,=[s for s in solids if BRepClass3d_SolidClassifier(s,gp_Pnt(.35,.4,.1),1e-8).State()==TopAbs_IN]
path=d/'right-extended-trial-solid.step'
writer=STEPControl_Writer()
assert writer.Transfer(kept,STEPControl_AsIs)==IFSelect_RetDone and writer.Write(str(path))==IFSelect_RetDone
body=g['read'](path)
report=dict(reimportSolids=len(list(g['members'](body,TopAbs_SOLID))), retainedNativeVolumeMm3=g['volume'](kept),valid=BRepCheck_Analyzer(body).IsValid(),faces=len(list(g['members'](body,TopAbs_FACE))),sourceVolumeMm3=g['volume'](src),splitVolumesMm3=[g['volume'](s) for s in solids],volumeBalanceResidualMm3=abs(sum(g['volume'](s) for s in solids)-g['volume'](src)),curvatureOfExtensionsQualified=False)
(d/'right-extended-trial-metrics.json').write_text(json.dumps(report,indent=2)+'\n')
print(report)
assert report['reimportSolids']==1, 'STEP round trip lost the closed solid'
