import fnmatch


def ignored(path, patterns):
    return any(fnmatch.fnmatch(path, p) for p in patterns)
