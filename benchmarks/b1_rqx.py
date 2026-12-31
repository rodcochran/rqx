import argparse
import asyncio
import json
import resource
import sys
import time

import rqx

TARGET_URL = "http://localhost:8080/json"
MAX_CONNECTIONS = 1500
# ru_maxrss is bytes on macOS and KiB on Linux.
MAXRSS_UNIT = 1 if sys.platform == "darwin" else 1024


async def run(client, url, concurrency, duration):
    """Requests for `url` completed by `concurrency` workers sharing `client` over `duration` seconds."""
    count = 0

    async def worker():
        nonlocal count
        deadline = time.monotonic() + duration
        while time.monotonic() < deadline:
            try:
                r = await client.get(url)
                _ = r.content
                count += 1
            except Exception:
                pass

    await asyncio.gather(*[worker() for _ in range(concurrency)])
    return count


async def main():
    p = argparse.ArgumentParser()
    p.add_argument("--c", type=int, required=True)
    p.add_argument("--warmup", type=int, default=3)
    p.add_argument("--measure", type=int, default=15)
    p.add_argument("--run", type=int, default=1)
    p.add_argument(
        "--base-url",
        action="store_true",
        help="request a relative path under a client base_url",
    )
    args = p.parse_args()

    origin, path = TARGET_URL.rsplit("/", 1)
    base_url, url = (origin, f"/{path}") if args.base_url else (None, TARGET_URL)

    transport = rqx.AsyncHTTPTransport(
        max_connections=MAX_CONNECTIONS,
        max_keepalive_connections=MAX_CONNECTIONS,
    )
    async with rqx.AsyncClient(transport=transport, base_url=base_url) as client:
        # Warm up and measure on the same client, so the measured window starts with a warm pool.
        await run(client, url, args.c, args.warmup)
        count = await run(client, url, args.c, args.measure)

    peak_rss_mb = (
        resource.getrusage(resource.RUSAGE_SELF).ru_maxrss * MAXRSS_UNIT / (1 << 20)
    )
    print(
        json.dumps(
            {
                "client": "rqx",
                "concurrency": args.c,
                "run": args.run,
                "rps": count / args.measure,
                "peak_rss_mb": peak_rss_mb,
                "measure_seconds": args.measure,
                "count": count,
            }
        )
    )


if __name__ == "__main__":
    asyncio.run(main())
