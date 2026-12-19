REGISTRY = {}


def register(name):
    def wrap(f):
        REGISTRY[name] = f
        return f
    return wrap
