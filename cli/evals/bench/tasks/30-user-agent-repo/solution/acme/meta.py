"""Package metadata helpers."""
from ._version import __version__


def get_version():
    """The package version."""
    return __version__


def project_url():
    return "https://acme.example/sync"
