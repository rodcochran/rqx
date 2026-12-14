"""A login in the URL, where rqx differs from httpx.

The shared behavior is in tests/equivalence/test_auth.py.
"""

import rqx


def test_authorization_header_wins_over_the_url_login(flaky_server):
    """httpx sends the URL login instead."""
    url = flaky_server.replace("http://", "http://user:pass@")
    resp = rqx.Client().get(f"{url}/echo-headers", headers={"Authorization": "Mine"})
    sent = [value for name, value in resp.json() if name.lower() == "authorization"]
    assert sent == ["Mine"]


def test_response_url_does_not_contain_the_login(flaky_server):
    """httpx keeps it."""
    url = flaky_server.replace("http://", "http://user:pass@")
    resp = rqx.Client().get(f"{url}/echo-headers")
    assert str(resp.url) == f"{flaky_server}/echo-headers"
