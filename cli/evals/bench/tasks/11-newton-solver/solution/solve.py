def f(x): return x ** 3 - 2 * x - 5
def df(x): return 3 * x ** 2 - 2

def newton(x, tol=1e-12, steps=50):
    for _ in range(steps):
        step = f(x) / df(x)
        x -= step
        if abs(step) < tol:
            return x
    raise RuntimeError("did not converge")

if __name__ == "__main__":
    print(f"{newton(2.0):.10f}")
