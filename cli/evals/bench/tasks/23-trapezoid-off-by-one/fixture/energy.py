import math
from integrate import trapezoid


def power(t):
    """Heater power in watts at time t in seconds: warm-up then steady."""
    return 1500 + 500 * math.exp(-t / 30)


print("energy (J):", round(trapezoid(power, 0, 600, 600), 1))
