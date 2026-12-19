def median(xs):
    s = sorted(xs)
    n = len(s)
    mid = n // 2
    if n % 2 == 0:
        return (s[mid] + s[mid + 1]) / 2
    return s[mid]
