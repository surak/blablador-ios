from shop import pricing

def line(items):
    return f"Total: {pricing.compute_total(items, tax=0):.2f}"
