def to_seconds(text):
    """Parses a duration such as '250ms', '2s', '1.5m' or '3' (seconds) into seconds as a float."""
    text = text.strip()
    if text.endswith("ms"):
        return float(text[:-2]) / 1000
    if text.endswith("s"):
        return float(text[:-1])
    if text.endswith("m"):
        return float(text[:-1]) * 60
    return float(text)
