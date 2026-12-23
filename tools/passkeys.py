#!/usr/bin/env python3
"""Refresh core/src/passkey_sites.txt, the sites Watchtower suggests a passkey for (core/src/findings.rs): those of
the 2factorauth passkey directory that take one to sign in ("passwordless"), not the ones that only take it as a
second step after the password ("mfa").

    python3 tools/passkeys.py [passwordless.json]   # default: download from passkeys-api.2fa.directory
"""
import datetime
import json
import sys
import urllib.request

# Offices under a domain others share, which the list can't tell apart: every site of the state would be one.
SKIP = {"drs.ct.gov"}
URL = "https://passkeys-api.2fa.directory/v1/passwordless.json"
if len(sys.argv) > 1:
    src = open(sys.argv[1], encoding="utf-8").read()
else:
    # Cloudflare turns Python's own user agent away.
    src = urllib.request.urlopen(urllib.request.Request(URL, headers={"User-Agent": "plaintext-tools"})).read().decode()
sites = sorted(d.encode("idna").decode().lower() for d, e in json.loads(src).items() if e.get("passwordless") in ("allowed", "required") and d not in SKIP)
assert len(sites) > 150, f"only {len(sites)} sites: did the format change?"
out = "core/src/passkey_sites.txt"
with open(out, "w") as f:
    f.write(f"# Sites that take a passkey to sign in, {datetime.date.today()}, from {URL}\n# by the 2factorauth passkey directory (https://passkeys.2fa.directory, CC BY 4.0), its domains only, by tools/passkeys.py.\n")
    f.write("\n".join(sites) + "\n")
print(f"{len(sites)} sites -> {out}")
