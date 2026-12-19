import time


class Bucket:
    def __init__(self, rate):
        self.rate, self.last = rate, 0.0

    def wait(self):
        now = time.monotonic()
        d = self.last + 1 / self.rate - now
        self.last = max(now, self.last + 1 / self.rate)
        return max(0.0, d)
