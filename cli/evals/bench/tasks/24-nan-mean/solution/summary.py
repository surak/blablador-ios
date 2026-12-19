import csv, math, statistics

with open("air.csv") as f:
    rows = list(csv.DictReader(f))
for col in ("ozone", "pm25"):
    values = []
    for r in rows:
        try:
            v = float(r[col])
        except ValueError:
            continue
        if not math.isnan(v) and v != -999:
            values.append(v)
    print(col, round(statistics.mean(values), 3))
