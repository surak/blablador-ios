from datetime import date

def parse(text):
    """Parse YYYY-MM-DD or DD.MM.YYYY."""
    if "-" in text:
        y, m, d = text.split("-")
    else:
        d, m, y = text.split(".")
    return date(int(y), int(m), int(d))
