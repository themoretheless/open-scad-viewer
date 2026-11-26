"""Independent volume enclosure for the steinmetz-unequal-cap regression."""
from fractions import Fraction
from math import isqrt


def volume_bounds(scale):
    # In the positive y half-space the x width is 2 sqrt(1-y²).
    # The retained z height is max(0, sqrt((3/4)²-y²)-1/4).
    # Both decrease, so interval endpoints give Darboux bounds.
    assert scale > 0 and scale % 4 == 0
    radius = 3 * scale // 4
    cap = scale // 4
    lower = upper = 0
    for y in range(radius + 1):
        a = scale**2 - y**2
        b = radius**2 - y**2
        x, z = isqrt(a), isqrt(b)
        if y:
            lower += x * max(0, z - cap)
        if y < radius:
            upper += (x + (x*x < a)) * max(0, z + (z*z < b) - cap)
    return tuple(Fraction(4*s, scale**3) for s in (lower, upper))


if __name__ == "__main__":
    lo, hi = volume_bounds(1 << 16)
    assert hi - lo < Fraction(1, 10000)
    print(f"{lo} <= V <= {hi} mm³")
    print(float(lo), float(hi))
