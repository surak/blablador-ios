from units import to_seconds


def timeout(cfg):
    """Request timeout in seconds."""
    return to_seconds(cfg["timeout"])
