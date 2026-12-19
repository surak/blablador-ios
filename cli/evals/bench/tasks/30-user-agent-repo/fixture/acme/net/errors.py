class HTTPError(Exception):
    def __init__(self, status):
        super().__init__(f'HTTP {status}')
        self.status = status
