"""Sorts version strings by Semantic Versioning 2.0.0 precedence (semver.org, section 11)."""
import sys


def key(version):
    core, _, pre = version.split("+", 1)[0].partition("-")
    nums = tuple(int(x) for x in core.split("."))
    if not pre:
        return nums, (1,)
    ids = tuple((0, int(p), "") if p.isdigit() else (1, 0, p) for p in pre.split("."))
    return nums, (0, ids)


def sort_versions(versions):
    return sorted(versions, key=key)


if __name__ == "__main__":
    print("\n".join(sort_versions(open(sys.argv[1] if len(sys.argv) > 1 else "versions.txt").read().split())))
