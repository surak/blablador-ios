import math
from constants import G


def period(body, altitude):
    """Period in seconds of a circular orbit at altitude (m) above body's surface."""
    r = body["radius"] + altitude
    return 2 * math.pi * math.sqrt(r ** 3 / (G * body["mass"]))


def speed(body, altitude):
    """Speed in m/s on a circular orbit at altitude (m)."""
    return math.sqrt(G * body["mass"] / (body["radius"] + altitude))
