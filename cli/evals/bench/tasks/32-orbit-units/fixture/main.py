from bodies import EARTH, MARS
from orbit import period
from escape import escape_velocity

print(f"ISS period: {period(EARTH, 420e3) / 60:.1f} min")
print(f"Earth escape velocity: {escape_velocity(EARTH) / 1000:.2f} km/s")
print(f"Mars escape velocity: {escape_velocity(MARS) / 1000:.2f} km/s")
