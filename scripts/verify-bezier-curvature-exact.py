"""Prove |principal curvature| < limit on a polynomial Bezier patch (python-flint)."""
import json
import sys
from fractions import Fraction
from math import comb, factorial, lcm
from pathlib import Path
from flint import fmpz_poly


def split(rows):
    left, right = [], []
    while rows:
        scale = 1 << (len(rows) - 1)
        left.append([scale*x for x in rows[0]])
        right.append([scale*x for x in rows[-1]])
        rows = [[x+y for x, y in zip(a,b)] for a,b in zip(rows,rows[1:])]
    return left, right[::-1]


def positive(poly, m, n, stride):
    # Recover ordinary Bernstein ordinates with a single positive common scale.
    row_scales = [factorial(i)*factorial(m-i) for i in range(m+1)]
    col_scales = [factorial(j)*factorial(n-j) for j in range(n+1)]
    rows = [[poly[i*stride+j]*row_scales[i]*col_scales[j] for j in range(n+1)] for i in range(m+1)]
    stack = [(rows,0)]
    leaves = 0
    while stack:
        grid, depth = stack.pop()
        if all(min(row)>0 for row in grid):
            leaves += 1
            continue
        if depth >= 24 or min(grid[0][0],grid[-1][0],grid[0][-1],grid[-1][-1]) <= 0:
            raise ValueError('Strict positive bound unconfirmed')
        for half in split(grid):
            stack.append((list(zip(*half)),depth+1))
    return leaves


def certify(surface, limit):
    p = [[[Fraction(x) for x in point] for point in row] for row in surface['controlPoints']]
    m,n = len(p)-1,len(p[0])-1
    for axis, degree in [('U',m),('V',n)]:
        assert surface['degree'+axis]==degree and surface['knots'+axis]==[0]*(degree+1)+[1]*(degree+1)
    assert len(surface['weights'])==len(p)
    assert all(len(row)==n+1 and all(w==1 for w in row) for row in surface['weights'])
    assert all(len(row)==n+1 and all(len(point)==3 for point in row) for row in p)
    scale=lcm(*(x.denominator for row in p for point in row for x in point))
    stride=16*n+1
    def polynomial(grid):
        a,b=len(grid)-1,len(grid[0])-1
        coeff=[0]*(a*stride+b+1)
        for i,row in enumerate(grid):
            for j,v in enumerate(row):
                coeff[i*stride+j]=int(v)*comb(a,i)*comb(b,j)
        return fmpz_poly(coeff)
    def diff(grid,axis):
        if axis: return list(zip(*diff(list(zip(*grid)),0)))
        return [[(len(grid)-1)*(y-x) for x,y in zip(a,b)] for a,b in zip(grid,grid[1:])]
    # In homogeneous Bernstein coordinates each derivative has common
    # denominator scale*(1+x)^m*(1+y)^n after degree elevation.
    xbase=fmpz_poly([1]+[0]*(stride-1)+[1])
    ybase=fmpz_poly([1,1])
    denom=scale*xbase**m*ybase**n
    def derivative(i,j):
        result=[]
        for axis in range(3):
            grid=[[int(point[axis]*scale) for point in row] for row in p]
            for direction in [0]*i+[1]*j: grid=diff(grid,direction)
            result.append(polynomial(grid)*xbase**i*ybase**j)
        return result
    def dot(a,b): return sum(x*y for x,y in zip(a,b))
    u,v=derivative(1,0),derivative(0,1)
    normal=[u[(i+1)%3]*v[(i+2)%3]-u[(i+2)%3]*v[(i+1)%3] for i in range(3)]
    d=dot(normal,normal)
    a,b,c=[dot(normal,derivative(i,j)) for i,j in [(2,0),(1,1),(0,2)]]
    trace=dot(v,v)*a-2*dot(u,v)*b+dot(u,u)*c
    gauss=a*c-b*b
    # Positive sum and product of limit^2-k_i^2 bound both eigenvalues.
    numerator=(trace**2-2*d*gauss)*denom**2
    s=2*limit**2*d**3-numerator
    t=limit**4*d**4-limit**2*d*numerator+gauss**2*denom**4
    return {key:positive(poly,k*m,k*n,stride) for key,poly,k in
            [('regular',d,4),('sum',s,12),('product',t,16)]}


if __name__=='__main__':
    for arg in sys.argv[1:]:
        print(arg,certify(json.loads(Path(arg).read_text()),10),flush=True)
