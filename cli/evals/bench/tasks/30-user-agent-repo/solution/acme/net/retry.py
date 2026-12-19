from .headers import default_headers


def retry_headers(attempt):
    h = default_headers()
    h["X-Retry"] = str(attempt)
    return h
