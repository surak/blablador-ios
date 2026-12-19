import csv, statistics

with open("air.csv") as f:
    rows = list(csv.DictReader(f))
for col in ("ozone", "pm25"):
    values = []
    for r in rows:
        try:
            values.append(float(r[col]))
        except ValueError:
            values.append(float("nan"))
    print(col, round(statistics.mean(values), 3))
