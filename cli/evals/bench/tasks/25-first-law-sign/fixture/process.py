from thermo import process

q, w, du = process.isobaric(1.0, 1e5, 0.010, 0.020)
print(f"isobaric: Q={q:.1f} J W={w:.1f} J dU={du:.1f} J")
q, w, du = process.isothermal(1.0, 300.0, 0.010, 0.020)
print(f"isothermal: Q={q:.1f} J W={w:.1f} J dU={du:.1f} J")
