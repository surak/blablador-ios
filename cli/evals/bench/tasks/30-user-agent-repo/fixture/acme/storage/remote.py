from ..net.client import Client


def listing(url):
    c = Client()
    return {'url': url, 'headers': c.headers_for()}
