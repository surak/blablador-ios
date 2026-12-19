from ..meta import get_version


def default_headers():
    return {"User-Agent": f"acme/{get_version()}", "Accept": "application/json"}
