from .headers import default_headers

_DEFAULT = default_headers()


class Session:
    def __init__(self):
        self.headers = dict(_DEFAULT)
