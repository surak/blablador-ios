from urllib.parse import urljoin


def api(base, path):
    return urljoin(base.rstrip('/') + '/', path.lstrip('/'))
