"""Response surface: status, text, json(), classification, final URL."""

import json
import uuid

import pytest


def test_status_text_and_json_on_a_plain_200(lib, flaky_server):
    resp = lib.client().get(f"{flaky_server}/streamable")
    assert resp.status_code == 200
    assert resp.text == '{"streamed": true}'
    assert resp.json() == {"streamed": True}
    assert resp.is_success
    assert not resp.is_redirect


def test_json_round_trips_a_posted_document(lib, flaky_server):
    payload = {"a": [1, 2.5, "x", None, True], "b": {"nested": "ü"}}
    resp = lib.client().post(f"{flaky_server}/reflect-json", json=payload)
    assert resp.status_code == 200
    assert resp.json() == payload


def test_unfollowed_redirect_is_a_redirect(lib, flaky_server):
    resp = lib.client(follow_redirects=False).get(f"{flaky_server}/redirect-once")
    assert resp.status_code == 302
    assert resp.is_redirect
    assert not resp.is_success
    assert resp.headers["location"] == "/streamable"


@pytest.mark.parametrize("status", [300, 301, 302, 303, 304, 307, 308])
def test_every_3xx_is_a_redirect(lib, flaky_server, status):
    client = lib.client(follow_redirects=False)
    assert client.get(f"{flaky_server}/redirect/{status}").is_redirect is True
    assert client.get(f"{flaky_server}/no-location/{status}").is_redirect is True


@pytest.mark.parametrize(
    "path,expected",
    [
        ("/redirect/300", False),
        ("/redirect/301", True),
        ("/redirect/302", True),
        ("/redirect/303", True),
        ("/redirect/304", False),
        ("/redirect/307", True),
        ("/redirect/308", True),
        ("/no-location/302", False),
        ("/no-location/304", False),
        ("/streamable", False),
    ],
)
def test_has_redirect_location(lib, flaky_server, path, expected):
    """True only for a redirect that follow_redirects=True would follow."""
    resp = lib.client(follow_redirects=False).get(f"{flaky_server}{path}")
    assert resp.has_redirect_location is expected


REDIRECT_PROPERTIES_BY_PATH = [
    ("/redirect/302", True, True),
    ("/redirect/304", True, False),
    ("/no-location/304", True, False),
    ("/streamable", False, False),
]


@pytest.mark.parametrize(
    "path,is_redirect,has_redirect_location", REDIRECT_PROPERTIES_BY_PATH
)
def test_redirect_properties_when_streaming(
    lib, flaky_server, path, is_redirect, has_redirect_location
):
    client = lib.client(follow_redirects=False)
    with client.stream("GET", f"{flaky_server}{path}") as resp:
        assert resp.is_redirect is is_redirect
        assert resp.has_redirect_location is has_redirect_location


@pytest.mark.asyncio
@pytest.mark.parametrize(
    "path,is_redirect,has_redirect_location", REDIRECT_PROPERTIES_BY_PATH
)
async def test_redirect_properties_when_streaming_async(
    lib, flaky_server, path, is_redirect, has_redirect_location
):
    async with lib.async_client(follow_redirects=False) as client:
        async with client.stream("GET", f"{flaky_server}{path}") as resp:
            assert resp.is_redirect is is_redirect
            assert resp.has_redirect_location is has_redirect_location


def test_client_error_classification(lib, flaky_server):
    resp = lib.client().delete(f"{flaky_server}/no-such-route")
    assert resp.status_code == 404
    assert resp.is_client_error
    assert not resp.is_success


def test_server_error_classification(lib, flaky_server):
    resp = lib.client().get(f"{flaky_server}/flaky?request_id={uuid.uuid4()}")
    assert resp.status_code == 503
    assert resp.is_server_error
    assert not resp.is_success


def test_final_url_after_following_a_redirect(lib, flaky_server):
    resp = lib.client(follow_redirects=True).get(f"{flaky_server}/redirect-once")
    assert resp.status_code == 200
    assert str(resp.url) == f"{flaky_server}/streamable"


# ----- https://github.com/rodcochran/rqx/issues/189 -----


def test_raise_for_status_returns_the_response(lib, flaky_server):
    resp = lib.client().get(f"{flaky_server}/streamable")
    assert resp.raise_for_status() is resp


def test_status_error_carries_the_response(lib, flaky_server):
    resp = lib.client().delete(f"{flaky_server}/no-such-route")
    with pytest.raises(lib.module.HTTPStatusError) as caught:
        resp.raise_for_status()
    assert caught.value.response.status_code == 404


def test_elapsed_is_a_timedelta(lib, flaky_server):
    resp = lib.client().get(f"{flaky_server}/streamable")
    assert resp.elapsed.total_seconds() >= 0


def test_invalid_json_raises_json_decode_error(lib, canned_server):
    body = b"<html>"
    head = f"HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {len(body)}\r\n\r\n"
    resp = lib.client().get(canned_server(head.encode() + body))
    with pytest.raises(json.JSONDecodeError):
        resp.json()


@pytest.mark.parametrize(
    ("method", "path"), [("DELETE", "/no-such-route"), ("GET", "/redirect-once")]
)
def test_status_error_message_matches(lib, flaky_server, method, path):
    """Same text as httpx, including the redirect location and the MDN line."""
    resp = lib.client().request(method, f"{flaky_server}{path}")
    with pytest.raises(lib.module.HTTPStatusError) as caught:
        resp.raise_for_status()
    expected = {
        "/no-such-route": (
            f"Client error '404 Not Found' for url '{flaky_server}/no-such-route'\n"
            "For more information check: https://developer.mozilla.org/en-US/docs/Web/HTTP/Status/404"
        ),
        "/redirect-once": (
            f"Redirect response '302 Found' for url '{flaky_server}/redirect-once'\n"
            "Redirect location: '/streamable'\n"
            "For more information check: https://developer.mozilla.org/en-US/docs/Web/HTTP/Status/302"
        ),
    }[path]
    assert str(caught.value) == expected
