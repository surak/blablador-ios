import math


def is_right_triangle(a, b, c):
    """True if positive side lengths a, b, c (given in any order) form a right triangle."""
    a, b, c = sorted((a, b, c))
    return math.isclose(a * a + b * b, c * c, rel_tol=1e-9)
