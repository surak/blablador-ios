from shop import pricing

def line(items):
    return f"Total: {pricing.calc_total(items, tax=0):.2f}"
