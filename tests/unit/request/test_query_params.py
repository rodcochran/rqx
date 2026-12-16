"""`params=` scalar coercion (https://github.com/rodcochran/rqx/issues/115).

httpx accepts str / int / float / bool / None values and stringifies them
its way: bools are lowercase, None drops the key, floats keep Python's
`str()` formatting. Every test reads the query back off `resp.url`.
"""

from types import MappingProxyType

import pytest
import rqx


def _query(url) -> str:
    """`resp.url` is an `rqx.URL` (https://github.com/rodcochran/rqx/issues/59),
    so go through `str()` rather than slicing it directly."""
    url = str(url)
    return url.split("?", 1)[1] if "?" in url else ""


def test_int_value_is_stringified(flaky_server):
    resp = rqx.get(f"{flaky_server}/streamable", params={"page": 1})
    assert resp.status_code == 200
    assert _query(resp.url) == "page=1"


def test_bool_values_use_httpx_lowercase(flaky_server):
    resp = rqx.get(f"{flaky_server}/streamable", params={"on": True, "off": False})
    assert _query(resp.url) == "on=true&off=false"


def test_float_value_is_stringified(flaky_server):
    resp = rqx.get(f"{flaky_server}/streamable", params={"ratio": 0.5})
    assert _query(resp.url) == "ratio=0.5"


def test_float_keeps_python_formatting(flaky_server):
    """`str(1e16)` is `1e+16` in Python; Rust would print all the digits.
    httpx sends Python's form, so rqx must too. The `+` is percent-encoded."""
    resp = rqx.get(f"{flaky_server}/streamable", params={"big": 1e16})
    assert _query(resp.url) == "big=1e%2B16"


def test_int_beyond_i64_is_stringified(flaky_server):
    resp = rqx.get(f"{flaky_server}/streamable", params={"n": 2**64})
    assert _query(resp.url) == "n=18446744073709551616"


def test_none_value_sends_an_empty_value(flaky_server):
    """httpx's `primitive_value_to_str(None)` is `""`, so the key stays with
    nothing after the `=` (https://github.com/rodcochran/rqx/issues/59)."""
    resp = rqx.get(f"{flaky_server}/streamable", params={"keep": "x", "blank": None})
    assert _query(resp.url) == "keep=x&blank="


def test_only_none_values_still_send_the_keys(flaky_server):
    resp = rqx.get(f"{flaky_server}/streamable", params={"blank": None})
    assert _query(resp.url) == "blank="


def test_str_values_pass_through_encoded(flaky_server):
    resp = rqx.get(f"{flaky_server}/streamable", params={"q": "a b&c"})
    assert _query(resp.url) == "q=a+b%26c"


def test_mapping_order_is_preserved(flaky_server):
    """Dict insertion order is the wire order, like httpx."""
    ordered = {"e": 1, "d": 2, "c": 3, "b": 4, "a": 5}
    resp = rqx.get(f"{flaky_server}/streamable", params=ordered)
    assert _query(resp.url) == "e=1&d=2&c=3&b=4&a=5"


def test_non_dict_mapping_is_accepted(flaky_server):
    resp = rqx.get(f"{flaky_server}/streamable", params=MappingProxyType({"page": 2}))
    assert _query(resp.url) == "page=2"


def test_a_query_string_is_accepted_as_params(flaky_server):
    resp = rqx.get(f"{flaky_server}/streamable", params="page=1&page=2")
    assert _query(resp.url) == "page=1&page=2"


def test_an_unusable_params_type_raises_type_error(flaky_server):
    with pytest.raises(TypeError, match="mapping"):
        rqx.get(f"{flaky_server}/streamable", params=1)  # ty: ignore[invalid-argument-type]


def test_sequence_values_repeat_the_key(flaky_server):
    resp = rqx.get(f"{flaky_server}/streamable", params={"ids": [1, 2]})
    assert _query(resp.url) == "ids=1&ids=2"


def test_unsupported_value_type_raises_type_error(flaky_server):
    with pytest.raises(TypeError, match="str, int, float, bool, or None"):
        rqx.get(f"{flaky_server}/streamable", params={"k": {"nested": 1}})  # ty: ignore[invalid-argument-type]


def test_non_str_key_raises_type_error(flaky_server):
    with pytest.raises(TypeError, match="keys must be str"):
        rqx.get(f"{flaky_server}/streamable", params={1: "a"})  # ty: ignore[invalid-argument-type]


def test_non_str_key_with_none_value_still_raises(flaky_server):
    """Key validation must not be skipped by the None short-circuit."""
    with pytest.raises(TypeError, match="keys must be str"):
        rqx.get(f"{flaky_server}/streamable", params={1: None})  # ty: ignore[invalid-argument-type]


def test_client_verbs_share_the_coercion(flaky_server):
    client = rqx.Client(base_url=flaky_server)
    resp = client.get("/streamable", params={"page": 1, "active": True})
    assert _query(resp.url) == "page=1&active=true"


@pytest.mark.asyncio
async def test_async_client_shares_the_coercion(flaky_server):
    async with rqx.AsyncClient() as client:
        resp = await client.get(
            f"{flaky_server}/streamable",
            params={"page": 1, "active": True, "ratio": 0.5, "empty": None},
        )
    assert _query(resp.url) == "page=1&active=true&ratio=0.5&empty="


# --- edge cases -------------------------------------------------------------


def test_empty_params_mapping_sends_no_query(flaky_server):
    resp = rqx.get(f"{flaky_server}/streamable", params={})
    assert resp.status_code == 200
    assert "?" not in str(resp.url)


def test_empty_string_key_and_value(flaky_server):
    resp = rqx.get(f"{flaky_server}/streamable", params={"": "x", "a": ""})
    assert _query(resp.url) == "=x&a="


def test_negative_int_value(flaky_server):
    resp = rqx.get(f"{flaky_server}/streamable", params={"n": -5})
    assert _query(resp.url) == "n=-5"


def test_integral_float_keeps_its_decimal(flaky_server):
    """`1.0` must not collapse to `1`; Python's str() keeps the `.0`."""
    resp = rqx.get(f"{flaky_server}/streamable", params={"r": 1.0})
    assert _query(resp.url) == "r=1.0"


def test_nan_and_inf_use_python_spelling(flaky_server):
    resp = rqx.get(
        f"{flaky_server}/streamable",
        params={"a": float("nan"), "b": float("inf"), "c": float("-inf")},
    )
    assert _query(resp.url) == "a=nan&b=inf&c=-inf"


def test_huge_float_uses_python_exponent_form(flaky_server):
    resp = rqx.get(f"{flaky_server}/streamable", params={"x": 1e300})
    assert _query(resp.url) == "x=1e%2B300"


def test_special_chars_in_key_are_encoded(flaky_server):
    resp = rqx.get(f"{flaky_server}/streamable", params={"a b&c=d": "1"})
    assert _query(resp.url) == "a+b%26c%3Dd=1"


def test_unicode_value_is_utf8_percent_encoded(flaky_server):
    resp = rqx.get(f"{flaky_server}/streamable", params={"q": "héllo"})
    assert _query(resp.url) == "q=h%C3%A9llo"


# --- params and a query already on the URL ----------------------------------
# https://github.com/rodcochran/rqx/issues/252: `params=` is appended to the
# URL's query, as requests does, instead of replacing it as httpx 0.28 does.


def test_params_are_appended_to_a_query_already_on_the_url(flaky_server):
    resp = rqx.get(f"{flaky_server}/streamable?foo=bar", params={"page": 1})
    assert _query(resp.url) == "foo=bar&page=1"


def test_a_key_in_both_keeps_both_values_url_first(flaky_server):
    resp = rqx.get(f"{flaky_server}/streamable?k=old&a=1", params={"k": "new"})
    assert _query(resp.url) == "k=old&a=1&k=new"


def test_repeated_keys_on_the_url_survive(flaky_server):
    resp = rqx.get(f"{flaky_server}/streamable?k=1&k=2", params={"b": "3"})
    assert _query(resp.url) == "k=1&k=2&b=3"


def test_the_url_query_is_kept_byte_for_byte(flaky_server):
    """Only `params` is encoded; the query the caller wrote is not re-encoded."""
    resp = rqx.get(f"{flaky_server}/streamable?q=a%20b&r=c+d", params={"s": "e f"})
    assert _query(resp.url) == "q=a%20b&r=c+d&s=e+f"


def test_empty_params_leave_the_url_query_alone(flaky_server):
    resp = rqx.get(f"{flaky_server}/streamable?foo=bar", params={})
    assert _query(resp.url) == "foo=bar"


def test_none_params_leave_the_url_query_alone(flaky_server):
    resp = rqx.get(f"{flaky_server}/streamable?foo=bar", params=None)
    assert _query(resp.url) == "foo=bar"


def test_an_empty_url_query_gets_no_leading_ampersand(flaky_server):
    resp = rqx.get(f"{flaky_server}/streamable?", params={"page": 1})
    assert _query(resp.url) == "page=1"


def test_a_query_string_as_params_is_appended(flaky_server):
    resp = rqx.get(f"{flaky_server}/streamable?foo=bar", params="page=1")
    assert _query(resp.url) == "foo=bar&page=1"


def test_client_verbs_append_params_to_the_url_query(flaky_server):
    client = rqx.Client(base_url=flaky_server)
    resp = client.get("/streamable?foo=bar", params={"page": 1})
    assert _query(resp.url) == "foo=bar&page=1"


@pytest.mark.asyncio
async def test_async_client_appends_params_to_the_url_query(flaky_server):
    async with rqx.AsyncClient() as client:
        resp = await client.get(
            f"{flaky_server}/streamable?foo=bar", params={"page": 1}
        )
    assert _query(resp.url) == "foo=bar&page=1"


def test_mapping_whose_items_raises_propagates_that_error(flaky_server):
    class Broken:
        def items(self):
            raise RuntimeError("boom")

    with pytest.raises(RuntimeError, match="boom"):
        rqx.get(f"{flaky_server}/streamable", params=Broken())  # ty: ignore[invalid-argument-type]


def test_bytes_value_raises_type_error(flaky_server):
    with pytest.raises(TypeError, match="str, int, float, bool, or None, got bytes"):
        rqx.get(f"{flaky_server}/streamable", params={"k": b"v"})  # ty: ignore[invalid-argument-type]
