"""A login in the URL is sent as basic auth, unless `auth=` says otherwise."""

import base64

import pytest


def _basic(userinfo: str) -> str:
    return f"Basic {base64.b64encode(userinfo.encode()).decode()}"


def _with_login(server: str, login: str) -> str:
    return server.replace("http://", f"http://{login}@")


def _authorization_headers(resp) -> list[str]:
    return [value for name, value in resp.json() if name.lower() == "authorization"]


@pytest.mark.parametrize(
    "login, userinfo",
    [
        ("user:pass", "user:pass"),
        ("a%40b:p%3Aw", "a@b:p:w"),
        ("user", "user:"),
    ],
    ids=["plain", "percent_encoded", "no_password"],
)
def test_url_login_is_sent_as_basic_auth(lib, flaky_server, login, userinfo):
    url = f"{_with_login(flaky_server, login)}/echo-headers"
    resp = lib.client().get(url)
    assert _authorization_headers(resp) == [_basic(userinfo)]


def test_base_url_login_is_sent_as_basic_auth(lib, flaky_server):
    client = lib.client(base_url=_with_login(flaky_server, "user:pass"))
    resp = client.get("/echo-headers")
    assert _authorization_headers(resp) == [_basic("user:pass")]


def test_auth_argument_replaces_the_url_login(lib, flaky_server):
    url = f"{_with_login(flaky_server, 'user:pass')}/echo-headers"
    resp = lib.client().get(url, auth=("other", "secret"))
    assert _authorization_headers(resp) == [_basic("other:secret")]
