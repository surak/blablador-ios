from units import to_seconds


def backoff(cfg, attempt):
    """Seconds to wait before retry number `attempt` (0-based): retry_base doubled per attempt."""
    # retry_base is given in ms
    return to_seconds(cfg["retry_base"]) / 1000 * 2 ** attempt
