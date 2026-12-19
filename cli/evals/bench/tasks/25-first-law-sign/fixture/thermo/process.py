from .constants import R
from . import work, first_law

CV, CP = 1.5 * R, 2.5 * R  # monatomic ideal gas, J/(mol K)


def isobaric(n, p, v1, v2):
    """Returns (heat added J, work by gas J, delta U J) for n mol at pressure p, volume v1 -> v2."""
    t1, t2 = p * v1 / (n * R), p * v2 / (n * R)
    q = n * CP * (t2 - t1)
    w = work.by_gas_isobaric(p, v1, v2)
    return q, w, first_law.delta_u(q, w)


def isothermal(n, T, v1, v2):
    """Returns (heat added J, work by gas J, delta U J) for n mol at temperature T, volume v1 -> v2."""
    w = work.by_gas_isothermal(n, T, v1, v2)
    q = w
    return q, w, first_law.delta_u(q, w)
