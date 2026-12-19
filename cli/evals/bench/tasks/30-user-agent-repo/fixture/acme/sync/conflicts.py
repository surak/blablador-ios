def newer(a, b):
    return a if a['mtime'] >= b['mtime'] else b
