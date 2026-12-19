from ..cli.config import CLIENT_VERSION


def headers(size):
    return {"User-Agent": "acme/" + CLIENT_VERSION, "Content-Length": str(size)}
