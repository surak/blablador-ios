import os


def flag(name):
    return os.environ.get(name, '') in ('1', 'true', 'yes')
