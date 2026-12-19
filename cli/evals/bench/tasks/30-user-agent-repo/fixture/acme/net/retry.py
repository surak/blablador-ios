RETRY_HEADERS = {"User-Agent": "acme/0.0.0", "X-Retry": "1"}


def retry_headers(attempt):
    h = dict(RETRY_HEADERS)
    h["X-Retry"] = str(attempt)
    return h
