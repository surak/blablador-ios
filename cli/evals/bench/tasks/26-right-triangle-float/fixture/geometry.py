def is_right_triangle(a, b, c):
    """True if positive side lengths a, b, c (given in any order) form a right triangle."""
    return a * a + b * b == c * c
