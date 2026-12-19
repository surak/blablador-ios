import json
from units import to_seconds


def delay(cfg):
    """Seconds between polls."""
    return to_seconds(cfg["poll"])


if __name__ == "__main__":
    print(delay(json.load(open("config.json"))))
