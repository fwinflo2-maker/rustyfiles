"""Run from any directory with Python 3.11+, cargo-audit and cargo-deny."""
import re
import subprocess
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def check_sources(packages):
    errors = []
    git = set()
    registry = "registry+https://github.com/rust-lang/crates.io-index"
    for package in packages:
        source = package.get("source")
        if source is None:
            continue
        if source == registry:
            if not re.fullmatch("[0-9a-f]{64}", package.get("checksum", "")):
                errors.append(package["name"] + ": missing or malformed registry checksum")
        elif source.startswith("git+"):
            url, _, commit = source.partition("#")
            git.add(url.split("?")[0])
            if not re.fullmatch("[0-9a-f]{40}", commit) or not re.search(
                r"[?&]rev=" + re.escape(commit) + r"(&|$)", url
            ):
                errors.append(package["name"] + ": expected a matching full Git revision")
        else:
            errors.append(package["name"] + ": unexpected dependency source")
    for url in sorted(git):
        print(url)
    return errors


def main():
    lock = (ROOT / "Cargo.lock").read_bytes()
    packages = tomllib.loads(lock.decode())["package"]
    errors = check_sources(packages)
    print(f"Checked {len(packages)} workspace lock entries", flush=True)
    for command in (["cargo", "audit"], ["cargo", "deny", "--locked", "check"]):
        try:
            subprocess.run(command, cwd=ROOT, check=True)
        except (OSError, subprocess.CalledProcessError) as error:
            errors.append(str(error))
    if (ROOT / "Cargo.lock").read_bytes() != lock:
        errors.append("Cargo.lock changed during the checks")
    for error in errors:
        print(error, file=sys.stderr)
    return int(bool(errors))


if __name__ == "__main__":
    sys.exit(main())
