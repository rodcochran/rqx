"""Cookie jar: accumulated across a redirect, scoped to the host that set it."""

import json

import pytest


def test_cookie_set_during_a_redirect_chain_is_sent_afterwards(lib, flaky_server):
    client = lib.client(follow_redirects=True)
    resp = client.get(f"{flaky_server}/cookies/set?session=abc")
    assert resp.json() == {"cookies": {"session": "abc"}}
    assert client.get(f"{flaky_server}/cookies").json() == {
        "cookies": {"session": "abc"}
    }


def test_cookie_is_not_sent_to_a_different_host(lib, flaky_server):
    """`localhost` and `127.0.0.1` are the same server but different hosts;
    a cookie set by one must not travel to the other."""
    client = lib.client(follow_redirects=True)
    client.get(f"{flaky_server}/cookies/set?session=abc")
    other = flaky_server.replace("localhost", "127.0.0.1")
    assert client.get(f"{other}/cookies").json() == {"cookies": {}}


def test_stream_sends_the_cookies_in_the_jar_when_it_is_entered(lib, flaky_server):
    """The jar can change between `stream()` and `with`; the newer value is sent."""
    client = lib.client(follow_redirects=True)
    client.get(f"{flaky_server}/cookies/set?session=old")
    stream = client.stream("GET", f"{flaky_server}/cookies")
    client.get(f"{flaky_server}/cookies/set?session=new")
    with stream as resp:
        assert json.loads(resp.read()) == {"cookies": {"session": "new"}}


@pytest.mark.asyncio
async def test_stream_sends_the_cookies_in_the_jar_when_it_is_entered_async(
    lib, flaky_server
):
    async with lib.async_client(follow_redirects=True) as client:
        await client.get(f"{flaky_server}/cookies/set?session=old")
        stream = client.stream("GET", f"{flaky_server}/cookies")
        await client.get(f"{flaky_server}/cookies/set?session=new")
        async with stream as resp:
            assert json.loads(await resp.aread()) == {"cookies": {"session": "new"}}
