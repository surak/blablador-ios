from .session import Session
from .retry import retry_headers
from . import upload


class Client:
    """HTTP client. Every request carries the headers from headers_for()."""

    def __init__(self):
        self.session = Session()

    @property
    def headers(self):
        return self.session.headers

    def headers_for(self, attempt=0):
        return dict(self.headers) if attempt == 0 else retry_headers(attempt)

    def upload_headers(self, size):
        return upload.headers(size)
