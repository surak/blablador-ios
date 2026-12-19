import math
G = 9.81

def range_m(speed_ms, angle_deg):
    """Horizontal range on flat ground, no drag."""
    return speed_ms ** 2 * math.sin(2 * math.radians(angle_deg)) / G
