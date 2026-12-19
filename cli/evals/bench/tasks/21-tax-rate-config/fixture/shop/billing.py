from . import config

_RATE = float(config.load()["tax_rate"])


def total(net_cents):
    """Gross amount in cents for a net amount in cents."""
    return round(net_cents * (1 + _RATE))
