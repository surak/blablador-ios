def compute_total(items, tax=0.2):
    return round(sum(p * q for p, q in items) * (1 + tax), 2)
