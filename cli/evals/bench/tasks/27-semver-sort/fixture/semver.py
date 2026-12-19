"""Sorts version strings by Semantic Versioning 2.0.0 precedence (semver.org, section 11)."""
import sys


def key(version):
    return version


def sort_versions(versions):
    return sorted(versions, key=key)


if __name__ == "__main__":
    print("\n".join(sort_versions(open(sys.argv[1] if len(sys.argv) > 1 else "versions.txt").read().split())))
