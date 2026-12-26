"""One bounded public GitHub API read for the desktop skill importer."""
import hashlib
import http.client
import os
import ssl
import sys

# No environment-provided TLS key log, credentials, proxy, CA file or netrc.
os.environ.clear()
endpoint, raw, limit = sys.argv[1:]
cap = int(limit)
if not endpoint.startswith("/repos/") or cap < 0 or cap > 6 * 1024 * 1024:
    sys.exit(1)
conn = http.client.HTTPSConnection("api.github.com", timeout=10, context=ssl.create_default_context())
try:
    conn.request("GET", endpoint, headers={
        "User-Agent": "Riggverk-Skill-Import",
        "Accept": "application/vnd.github.raw+json" if raw == "blob" else "application/vnd.github+json",
        "Accept-Encoding": "identity",
    })
    response = conn.getresponse()
    if response.status in (403, 429):
        sys.exit(3)
    if response.status != 200 or response.getheader("Content-Encoding", "identity") != "identity":
        sys.exit(2)
    data = response.read(cap + 1)
    if len(data) > cap:
        sys.exit(4)
    if raw == "blob":
        # Verify the Git object ID from the pinned tree, never trusting a filename.
        header = f"blob {len(data)}\0".encode("ascii")
        if hashlib.sha1(header + data, usedforsecurity=False).hexdigest() != endpoint.rsplit("/", 1)[-1]:
            sys.exit(5)
        sys.stdout.write(data.hex())
    else:
        data.decode("utf-8")
        sys.stdout.buffer.write(data)
finally:
    conn.close()
