"""Redirect semantics on every standard status, method and body included."""

from urllib.parse import quote

import pytest

ISSUE_116 = "https://github.com/rodcochran/rqx/issues/116"
PAYLOAD = {"k": 1}


@pytest.mark.parametrize(
    "status,expected_method,expected_body",
    [
        (301, "GET", ""),
        (302, "GET", ""),
        (303, "GET", ""),
        (307, "POST", '{"k":1}'),
        (308, "POST", '{"k":1}'),
    ],
)
def test_post_through_each_redirect_status(
    lib, flaky_server, status, expected_method, expected_body
):
    resp = lib.client(follow_redirects=True).post(
        f"{flaky_server}/redirect/{status}", json=PAYLOAD
    )
    echo = resp.json()
    assert resp.status_code == 200
    assert str(resp.url).endswith("/echo-body")
    assert (echo["method"], echo["body"]) == (expected_method, expected_body)


def test_put_survives_a_301(lib, flaky_server):
    """301 downgrades only POST; other methods are kept, like browsers."""
    resp = lib.client(follow_redirects=True).put(
        f"{flaky_server}/redirect/301", json=PAYLOAD
    )
    echo = resp.json()
    assert (echo["method"], echo["body"]) == ("PUT", '{"k":1}')


def test_302_downgrades_every_method_but_head(lib, flaky_server):
    resp = lib.client(follow_redirects=True).put(
        f"{flaky_server}/redirect/302", json=PAYLOAD
    )
    echo = resp.json()
    assert (echo["method"], echo["body"]) == ("GET", "")


def test_303_downgrades_every_method_but_head(lib, flaky_server):
    resp = lib.client(follow_redirects=True).put(
        f"{flaky_server}/redirect/303", json=PAYLOAD
    )
    echo = resp.json()
    assert (echo["method"], echo["body"]) == ("GET", "")


def test_relative_location_resolves_against_the_current_hop(lib, flaky_server):
    resp = lib.client(follow_redirects=True).get(f"{flaky_server}/nested/hop1")
    assert resp.status_code == 200
    assert str(resp.url) == f"{flaky_server}/nested/final"


def test_params_apply_to_the_first_request_only(lib, flaky_server):
    resp = lib.client(follow_redirects=True).get(
        f"{flaky_server}/redirect-once", params={"a": "1"}
    )
    assert str(resp.url) == f"{flaky_server}/streamable"


def test_location_query_survives_params_on_the_first_request(lib, flaky_server):
    target = f"{flaky_server}/echo-url/final?keep=1"
    resp = lib.client(follow_redirects=True).get(
        f"{flaky_server}/redirect-to", params={"url": target}
    )
    assert str(resp.url) == target


def test_redirect_loop_raises_too_many_redirects(lib, flaky_server):
    with pytest.raises(lib.module.TooManyRedirects):
        lib.client(follow_redirects=True, max_redirects=3).get(
            f"{flaky_server}/redirect-loop"
        )


@pytest.mark.parametrize("max_redirects,num_redirects", [(1, 1), (3, 2), (3, 3)])
def test_chain_within_max_redirects_is_followed(
    lib, flaky_server, max_redirects, num_redirects
):
    """https://github.com/rodcochran/rqx/issues/206"""
    resp = lib.client(follow_redirects=True, max_redirects=max_redirects).get(
        f"{flaky_server}/redirect-chain/{num_redirects}"
    )
    assert resp.status_code == 200
    assert str(resp.url) == f"{flaky_server}/redirect-chain/0"


@pytest.mark.asyncio
@pytest.mark.parametrize("max_redirects,num_redirects", [(1, 1), (3, 2), (3, 3)])
async def test_chain_within_max_redirects_is_followed_async(
    lib, flaky_server, max_redirects, num_redirects
):
    async with lib.async_client(
        follow_redirects=True, max_redirects=max_redirects
    ) as client:
        resp = await client.get(f"{flaky_server}/redirect-chain/{num_redirects}")
    assert resp.status_code == 200
    assert str(resp.url) == f"{flaky_server}/redirect-chain/0"


@pytest.mark.parametrize("max_redirects,num_redirects", [(1, 1), (3, 2), (3, 3)])
def test_chain_within_max_redirects_is_followed_when_streaming(
    lib, flaky_server, max_redirects, num_redirects
):
    client = lib.client(follow_redirects=True, max_redirects=max_redirects)
    with client.stream("GET", f"{flaky_server}/redirect-chain/{num_redirects}") as resp:
        assert resp.status_code == 200
        assert str(resp.url) == f"{flaky_server}/redirect-chain/0"


@pytest.mark.parametrize("max_redirects,num_redirects", [(0, 1), (1, 2), (3, 4)])
def test_chain_past_max_redirects_raises(
    lib, flaky_server, max_redirects, num_redirects
):
    client = lib.client(follow_redirects=True, max_redirects=max_redirects)
    with pytest.raises(lib.module.TooManyRedirects):
        client.get(f"{flaky_server}/redirect-chain/{num_redirects}")


@pytest.mark.asyncio
@pytest.mark.parametrize("max_redirects,num_redirects", [(0, 1), (1, 2), (3, 4)])
async def test_chain_past_max_redirects_raises_async(
    lib, flaky_server, max_redirects, num_redirects
):
    async with lib.async_client(
        follow_redirects=True, max_redirects=max_redirects
    ) as client:
        with pytest.raises(lib.module.TooManyRedirects):
            await client.get(f"{flaky_server}/redirect-chain/{num_redirects}")


@pytest.mark.parametrize("max_redirects,num_redirects", [(0, 1), (1, 2), (3, 4)])
def test_chain_past_max_redirects_raises_when_streaming(
    lib, flaky_server, max_redirects, num_redirects
):
    client = lib.client(follow_redirects=True, max_redirects=max_redirects)
    with pytest.raises(lib.module.TooManyRedirects), client.stream(
        "GET", f"{flaky_server}/redirect-chain/{num_redirects}"
    ):
        pass


def test_default_limit_follows_twenty_redirects(lib, flaky_server):
    client = lib.client(follow_redirects=True)
    assert client.get(f"{flaky_server}/redirect-chain/20").status_code == 200
    with pytest.raises(lib.module.TooManyRedirects):
        client.get(f"{flaky_server}/redirect-chain/21")


@pytest.mark.parametrize("status", [300, 301, 302, 303, 304, 307, 308])
def test_3xx_without_location_is_returned(lib, flaky_server, status):
    resp = lib.client(follow_redirects=True).get(f"{flaky_server}/no-location/{status}")
    assert resp.status_code == status


@pytest.mark.asyncio
async def test_3xx_without_location_is_returned_async(lib, flaky_server):
    async with lib.async_client(follow_redirects=True) as client:
        resp = await client.get(f"{flaky_server}/no-location/304")
    assert resp.status_code == 304


def test_3xx_without_location_is_returned_when_streaming(lib, flaky_server):
    client = lib.client(follow_redirects=True)
    with client.stream("GET", f"{flaky_server}/no-location/304") as resp:
        assert resp.status_code == 304


def test_3xx_without_location_does_not_count_as_a_redirect(lib, flaky_server):
    """With no redirects left, a 304 is still a normal response."""
    resp = lib.client(follow_redirects=True, max_redirects=0).get(
        f"{flaky_server}/no-location/304"
    )
    assert resp.status_code == 304


@pytest.mark.parametrize("status", [300, 304])
def test_300_and_304_are_not_followed_even_with_a_location(lib, flaky_server, status):
    resp = lib.client(follow_redirects=True).get(f"{flaky_server}/redirect/{status}")
    assert resp.status_code == status


@pytest.mark.parametrize("encoding", ["utf-8", "latin-1"])
def test_non_ascii_location_is_followed(lib, flaky_server, encoding):
    """An unescaped é in Location is percent-encoded as UTF-8 in the next request."""
    resp = lib.client(follow_redirects=True).get(
        f"{flaky_server}/redirect-non-ascii/{encoding}"
    )
    assert resp.status_code == 200
    assert str(resp.url) == f"{flaky_server}/echo-url/caf%C3%A9"


@pytest.mark.rqx_diverges(
    issue=ISSUE_116,
    reason="rqx drops Content-Type along with the body on a 301/302/303 downgrade; httpx keeps the header",
)
def test_content_type_survives_a_downgraded_redirect(lib, flaky_server):
    """httpx strips Content-Length and Transfer-Encoding when the method changes
    but leaves Content-Type on the body-less GET. rqx drops it with the body,
    which says nothing a receiver can use once there is no body."""
    resp = lib.client(follow_redirects=True).post(
        f"{flaky_server}/redirect/301", json=PAYLOAD
    )
    assert resp.json()["content_type"] == "application/json"


def test_cross_origin_redirect_drops_authorization(lib, flaky_server):
    """https://github.com/rodcochran/rqx/issues/205"""
    target = flaky_server.replace("localhost", "127.0.0.1") + "/echo-auth"
    resp = lib.client(follow_redirects=True).get(
        f"{flaky_server}/redirect-to?url={quote(target, safe='')}",
        headers={"Authorization": "Bearer tok"},
    )
    assert str(resp.url) == target
    assert resp.json()["authorization"] == ""


def test_same_origin_redirect_keeps_authorization(lib, flaky_server):
    target = f"{flaky_server}/echo-auth"
    resp = lib.client(follow_redirects=True).get(
        f"{flaky_server}/redirect-to?url={quote(target, safe='')}",
        headers={"Authorization": "Bearer tok"},
    )
    assert resp.json()["authorization"] == "Bearer tok"


@pytest.mark.parametrize("origin", ["same", "cross"])
def test_redirect_drops_hand_set_cookie(lib, flaky_server, origin):
    """The jar, not the first request's header, decides the next hop's cookies."""
    base = {
        "same": flaky_server,
        "cross": flaky_server.replace("localhost", "127.0.0.1"),
    }
    target = f"{base[origin]}/cookies"
    resp = lib.client(follow_redirects=True).get(
        f"{flaky_server}/redirect-to?url={quote(target, safe='')}",
        headers={"Cookie": "session=secret"},
    )
    assert resp.json() == {"cookies": {}}
