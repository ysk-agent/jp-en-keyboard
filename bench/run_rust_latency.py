#!/usr/bin/env python3
"""Run the Rust d1_latency bench with the Gemini connector surrogate.

The surrogate is fetched through dynamic_credentials and passed to the
Rust child process in its environment only; it is never printed, logged
or written to disk. The runtime swaps it for the real key on requests
to the registered host.
"""
import os
import subprocess
import sys

sys.path.insert(0, "/opt/muse/skills/custom-connector-setup/bin")
from dynamic_credentials import dynamic_credential_entry

ROOT = os.path.expanduser("~/workspace/jp-en-keyboard")


def main() -> int:
    entry = dynamic_credential_entry("custom.gemini-api", "access_token")
    env = dict(os.environ)
    env["GEMINI_API_KEY"] = str(entry["surrogate"]).strip()
    env["PATH"] = os.path.expanduser("~/.cargo/bin") + ":" + env.get("PATH", "")
    cmd = [
        "cargo", "run", "--release", "-p", "ime-adapters",
        "--example", "d1_latency", "--",
        os.path.join(ROOT, "bench/results.json"),
    ]
    proc = subprocess.run(cmd, cwd=ROOT, env=env)
    return proc.returncode


if __name__ == "__main__":
    raise SystemExit(main())
