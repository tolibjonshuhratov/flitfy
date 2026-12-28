"""Build-server helper. Commands:

keys DIR              unpack the FLITFY_KEYS secret into DIR
latest DIR VERSION    write latest.json, which tells installed copies about VERSION, and files.json
"""
import base64
import json
import os
import sys
from datetime import datetime, timezone

SITE = "https://tolibjonshuhratov.github.io/flitfy/downloads"
UPDATES = {
    "darwin-aarch64": "Flitfy.app.tar.gz",
    "darwin-x86_64": "Flitfy.app.tar.gz",
    "windows-x86_64": "Flitfy-windows.exe",
}


def keys(folder):
    k = json.loads(base64.b64decode(os.environ["FLITFY_KEYS"]))
    os.makedirs(folder, mode=0o700, exist_ok=True)
    for name, data in {
        "updater.key": k["updater_key"].encode(),
        "password": k["password"].encode(),
        "flitfy.p12": base64.b64decode(k["p12"]),
    }.items():
        with open(os.path.join(folder, name), "wb") as f:
            f.write(data)


def latest(folder, version):
    at = lambda name: os.path.join(folder, name)
    platforms = {}
    for platform, name in UPDATES.items():
        if os.path.exists(at(name + ".sig")):
            with open(at(name + ".sig")) as f:
                platforms[platform] = {"signature": f.read().strip(), "url": f"{SITE}/{name}?v={version}"}
    if platforms:
        now = datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
        with open(at("latest.json"), "w") as f:
            json.dump({"version": version, "pub_date": now, "platforms": platforms}, f, indent=2)
    with open(at("files.json"), "w") as f:
        json.dump([n for n in ("Flitfy-mac.dmg", "Flitfy-windows.exe") if os.path.exists(at(n))], f)


{"keys": keys, "latest": latest}[sys.argv[1]](*sys.argv[2:])
