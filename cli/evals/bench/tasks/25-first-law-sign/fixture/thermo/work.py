import math
from .constants import R


def by_gas_isobaric(p, v1, v2):
    """Work done BY the gas in J (positive when it expands) at constant pressure p (Pa), volume v1 -> v2 (m^3)."""
    return p * (v1 - v2)


def by_gas_isothermal(n, T, v1, v2):
    """Work done BY n mol of ideal gas in J (positive when it expands) at constant temperature T (K)."""
    return n * R * T * math.log(v2 / v1)
