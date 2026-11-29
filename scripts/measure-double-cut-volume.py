"""Compare retained transverse section areas against the exported solid's mass."""
import hashlib
import json
from math import comb
from pathlib import Path
import sys

import numpy as np
from OCP.BRepGProp import BRepGProp
from OCP.GProp import GProp_GProps
from OCP.IFSelect import IFSelect_RetDone
from OCP.STEPControl import STEPControl_Reader


def quadrature(cells):
    nodes, weights = np.polynomial.legendre.leggauss(6)
    return (((np.arange(cells)[:, None] + (nodes + 1)/2)/cells).ravel(),
            np.tile(weights/(2*cells), cells))


def bernstein(degree, parameter):
    return np.array([comb(degree, k)*parameter**k*(1-parameter)**(degree-k)
                     for k in range(degree+1)]).T


def retained_volume(panels, cells):
    t, weights = quadrature(cells)
    values = bernstein(5, t)
    derivative = bernstein(4, t)
    total = 0.
    for panel in panels:
        net = np.array(panel['controlPoints'])
        assert panel['degreeU'] == 5 and np.all(np.array(panel['weights']) == 1)
        xs = net[0,:,0]
        assert np.max(np.abs(net[:,:,0] - np.linspace(xs[0],xs[-1],len(xs)))) < 1e-12
        for v, w, longitudinal in zip(t, weights, bernstein(panel['degreeV'], t)):
            section = np.einsum('ijk,j->ik', net, longitudinal)
            x = section[0,0]
            # Undo z += x²/4. This shear preserves volume.
            poles = section[:,1:].copy()
            poles[:,1] -= x*x/4
            yz = values @ poles
            tangent = 5*derivative @ np.diff(poles, axis=0)
            det = yz[:,0]*tangent[:,1] - yz[:,1]*tangent[:,0]
            assert det.min() >= -1e-12
            # Each ray ends at the profile or the tetrahedron boundary y+z=1-x.
            scale = np.minimum(1., (1-x)/yz.sum(axis=1))
            removed = weights @ (det*scale**2)/2
            total += w*abs(xs[-1]-xs[0])*((1-x)**2/2 - removed)
    return float(total)


def main(directory):
    read = lambda name: json.loads((directory/name).read_text())
    center = read('double-cut-central-strip.json')
    panels = [read('left-exterior-continuation.json')['surface'], center['endPanels'][0]['surface'],
              center['surface'], center['endPanels'][1]['surface'], read('right-exterior-continuation.json')['surface']]
    # Beyond the last station the complete remaining triangle lies on the removed side.
    last = np.array(panels[-1]['controlPoints'])[:,-1,:]
    x = last[0,0]
    assert np.min(last[:,1]+last[:,2]-x*x/4) > 1-x
    intervals = sorted(sorted((p['controlPoints'][0][0][0],p['controlPoints'][0][-1][0])) for p in panels)
    assert abs(intervals[0][0]) < 1e-12 and abs(intervals[-1][1]-x)<1e-12
    assert all(abs(a[1]-b[0])<1e-12 for a,b in zip(intervals, intervals[1:]))
    volumes = [retained_volume(panels, cells) for cells in (32,64,128)]
    file = directory/'exterior-runout-solid.step'
    reader = STEPControl_Reader()
    assert reader.ReadFile(str(file)) == IFSelect_RetDone and reader.TransferRoots() == 1
    mass = GProp_GProps()
    BRepGProp.VolumeProperties_s(reader.OneShape(), mass, 1e-10)
    error = abs(volumes[-1]-mass.Mass())
    report = dict(inputSha256=hashlib.sha256(file.read_bytes()).hexdigest(),
                  sectionVolumesMm3=volumes, stepVolumeMm3=mass.Mass(), differenceMm3=error,
                  toleranceMm3=1e-7)
    print(json.dumps(report, indent=2))
    assert abs(volumes[-1]-volumes[-2]) < 1e-7 and error < 1e-7


if __name__ == '__main__':
    main(Path(sys.argv[1]))
