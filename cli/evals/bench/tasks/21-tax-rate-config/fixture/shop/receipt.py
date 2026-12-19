from . import config


def tax_line(net_cents):
    """The tax printed on a receipt, in cents."""
    return round(net_cents * float(config.DEFAULTS["tax_rate"]))
