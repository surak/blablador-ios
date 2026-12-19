import sys
from .about import about


def main(argv=None):
    argv = argv or sys.argv[1:]
    if argv[:1] == ['--version']:
        print(about())
        return 0
    print('usage: acme [--version]')
    return 2
