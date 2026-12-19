from acme.sync.plan import plan


def test_plan():
    assert plan(['a'], ['b']) == ['a', 'b']
