def plan(local, remote):
    return sorted(set(local) ^ set(remote))
