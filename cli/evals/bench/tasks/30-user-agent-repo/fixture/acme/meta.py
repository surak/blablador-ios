"""Package metadata helpers."""
import os


def get_version():
    """The package version, from the VERSION file shipped with sdist builds."""
    p = os.path.join(os.path.dirname(__file__), "VERSION")
    try:
        with open(p) as f:
            return f.read().strip()
    except OSError:
        return "0.0.0"


def project_url():
    return "https://acme.example/sync"
