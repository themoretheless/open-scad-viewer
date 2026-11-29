"""Validate the common section, curvature and displacement from trimmed STEP supports."""
import json
from fractions import Fraction
from pathlib import Path
import runpy
import sys

import numpy as np
from OCP.BRepBuilderAPI import BRepBuilderAPI_MakeVertex
from OCP.BRepExtrema import BRepExtrema_DistShapeShape
from OCP.TopAbs import TopAbs_FACE
from OCP.gp import gp_Pnt


def main(path,variant='joint'):
    here=Path(__file__).resolve().parent
    model=runpy.run_path(str(here/'verify-double-cut-left-turn-solid.py'))
    helpers=runpy.run_path(str(here/'build-station-hermite-panels.py'))
    peaks=runpy.run_path(str(here/'build-right-support-blends.py'))['peaks']
    certify=runpy.run_path(str(here/'verify-bezier-curvature-exact.py'))['certify']
    faces=list(model['members'](model['read'](path),TopAbs_FACE))
    panels=[]
    rows=[]
    for name,ids in [('left',[8,9]),('right',[42,40])]:
        data=json.loads(path.with_suffix(f'.corner-eight-{name}-{variant}.surface.json').read_text())
        p=np.array(data['controlPoints']);panels.append(np.vectorize(Fraction)(p))
        original=np.array(json.loads(path.with_suffix(f'.corner-eight-{name}.surface.json').read_text())['controlPoints'])
        ends=float(np.linalg.norm(p[[0,-1]]-original[[0,-1]],axis=2).max())
        rail_offsets=[]
        for j,face in zip([0,-1],ids):
            points=helpers['basis'](len(p)-1,np.linspace(0,1,65))@p[:,j]
            distances=[]
            for point in points:
                op=BRepExtrema_DistShapeShape(BRepBuilderAPI_MakeVertex(gp_Pnt(*point)).Vertex(),faces[face-1])
                assert op.IsDone()
                distances.append(op.Value())
            rail_offsets.append(max(distances))
        try:
            certificate=certify(data,10)
        except ValueError:
            certificate=None
        rows.append(dict(side=name,stationContourBoundMm=ends,supportFaces=ids,
                         maxSampleRailDistancesMm=rail_offsets,sampledPeakPerMm=peaks(p),certificate=certificate))
    left,right=panels
    jets=[left[-1]-right[0],6*(left[-1]-left[-2]-right[1]+right[0]),
          30*(left[-1]-2*left[-2]+left[-3]-right[2]+2*right[1]-right[0])]
    report=dict(panels=rows,fullSeamComponentBounds=[float(max(abs(j).flat)) for j in jets])
    path.with_suffix(f'.corner-eight-{variant}.metrics.json').write_text(json.dumps(report,indent=2)+'\n')
    print(report)

if __name__=='__main__':
    main(Path(sys.argv[1]),*sys.argv[2:])
