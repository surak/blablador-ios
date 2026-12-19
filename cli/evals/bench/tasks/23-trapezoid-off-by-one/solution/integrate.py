def trapezoid(f, a, b, n):
    """Composite trapezoidal rule for the integral of f from a to b with n equal intervals."""
    h = (b - a) / n
    s = 0.5 * (f(a) + f(b))
    for i in range(1, n):
        s += f(a + i * h)
    return s * h
