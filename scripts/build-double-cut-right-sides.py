"""Continue the two transverse boundary jets of the right-turn control net."""
import json
import sys
from fractions import Fraction
from pathlib import Path

import numpy as np


def main(directory):
    source = json.loads((directory/'right-g2-turn.surface.json').read_text())
    net = np.array(source['controlPoints'])
    assert net.shape == (6,6,3) and np.all(np.array(source['weights']) == 1)
    scale = Fraction(1,5)
    for side, rows in enumerate((net, net[::-1])):
        a,b,c = rows[:3]
        width = float(scale)
        controls = np.array([a+width*i*(a-b)+width*width*i*(i-1)/2*(a-2*b+c)
                             for i in range(6)])
        # All three boundary jets are degree-five polynomials in v. The
        # largest absolute Bernstein coefficient bounds each component.
        A,B,C = (np.vectorize(Fraction)(r) for r in (a,b,c))
        D,E,F = (np.vectorize(Fraction)(r) for r in controls[:3])
        bounds = [max(abs(x) for x in difference.flat) for difference in
                  (D-A,5*(E-D+scale*(B-A)),20*(F-2*E+D-scale**2*(C-2*B+A)))]
        assert bounds[0]==0 and max(bounds)<Fraction(1,10**12)
        path = directory/f'right-g2-side-{side}.surface.json'
        path.write_text(json.dumps({**source,'controlPoints':controls.tolist()})+'\n')
        print(side, [float(x) for x in bounds])


if __name__=='__main__':
    main(Path(sys.argv[1]))
