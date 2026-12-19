import configparser, os

DEFAULTS = {"tax_rate": "0.19", "currency": "EUR"}
PATH = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "settings.ini")


def load(path=None):
    """Returns the billing settings, falling back to DEFAULTS for missing keys."""
    cp = configparser.ConfigParser()
    cp.read(path or PATH)
    sec = cp["billing"] if cp.has_section("billing") else {}
    return {k: sec.get(k.replace("_", "-"), sec.get(k, v)) for k, v in DEFAULTS.items()}
