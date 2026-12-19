import math
from integrate import trapezoid

assert abs(trapezoid(math.sin, 0, math.pi, 1000) - 2) < 1e-5
assert abs(trapezoid(lambda x: x * x, 0, 3, 3000) - 9) < 1e-4
print("ok")
