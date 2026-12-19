from . import config


def total(net_cents):
    """Gross amount in cents for a net amount in cents."""
    return round(net_cents * (1 + float(config.load()["tax_rate"])))
