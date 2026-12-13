"""A cookie set by a retried response is sent on the next attempt.

httpx has no status retries, so this is not in the equivalence suite. Each test
starts with a stale `gate` cookie in the jar: the retry has to replace it.
"""

from urllib.parse import quote

import pytest
import rqx

RETRY_ONCE = rqx.Retry(total=1, backoff_factor=0.0, status_forcelist={503})


@pytest.fixture(params=["direct", "after_redirect"])
def gate_url(request, flaky_server):
    gate = f"{flaky_server}/cookies/gate"
    if request.param == "direct":
        return gate
    return f"{flaky_server}/redirect-to?url={quote(gate, safe='')}"


def test_retry_sends_the_cookie_set_by_the_failed_response(flaky_server, gate_url):
    client = rqx.Client(
        transport=rqx.HTTPTransport(retries=RETRY_ONCE), follow_redirects=True
    )
    client.get(f"{flaky_server}/cookies/set?gate=closed")

    resp = client.get(gate_url)

    assert resp.status_code == 200
    assert resp.num_retries == 1


@pytest.mark.asyncio
async def test_retry_sends_the_cookie_set_by_the_failed_response_async(
    flaky_server, gate_url
):
    client = rqx.AsyncClient(
        transport=rqx.AsyncHTTPTransport(retries=RETRY_ONCE), follow_redirects=True
    )
    await client.get(f"{flaky_server}/cookies/set?gate=closed")

    resp = await client.get(gate_url)

    assert resp.status_code == 200
    assert resp.num_retries == 1
