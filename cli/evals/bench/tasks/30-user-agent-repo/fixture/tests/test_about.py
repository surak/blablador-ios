from acme.cli.about import about


def test_about():
    assert about().startswith('acme sync ')
