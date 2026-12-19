from . import billing


def line_total(items):
    """items: (unit price in cents, quantity) pairs. Gross total in cents."""
    return billing.total(sum(p * q for p, q in items))


def quick_total(net_cents):
    """Gross total for a single net amount, used by the till."""
    return round(net_cents * 1.19)
