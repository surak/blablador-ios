import math
from constants import G


def escape_velocity(body):
    """Escape velocity from body's surface in m/s."""
    return math.sqrt(2 * G * body["mass"] / body["radius"])
