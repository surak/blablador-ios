from .plan import plan


def apply(local, remote):
    return [('copy', p) for p in plan(local, remote)]
