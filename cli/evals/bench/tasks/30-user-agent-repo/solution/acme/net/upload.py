from .headers import default_headers


def headers(size):
    h = default_headers()
    h["Content-Length"] = str(size)
    return h
