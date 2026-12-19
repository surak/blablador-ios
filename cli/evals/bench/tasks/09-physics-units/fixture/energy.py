MASS_KG = 1200.0
SPEED_KMH = 90.0

def kinetic_energy(mass_kg, speed):
    return 0.5 * mass_kg * speed ** 2

if __name__ == "__main__":
    print(f"{kinetic_energy(MASS_KG, SPEED_KMH):.1f} J")
