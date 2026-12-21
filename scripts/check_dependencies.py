"""Run from any directory with Python 3.11+, cargo-audit and cargo-deny."""
import re
import subprocess
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def normalize_git_url(url: str) -> str:
    return url.rstrip("/").removesuffix(".git").lower()


def load_allowed_git_urls(root: Path) -> set[str]:
    deny = tomllib.loads((root / "deny.toml").read_text(encoding="utf-8"))
    allowed = deny.get("sources", {}).get("allow-git", [])
    return {normalize_git_url(u) for u in allowed}


def load_local_package_names(root: Path) -> set[str]:
    names: set[str] = set()
    root_manifest = tomllib.loads((root / "Cargo.toml").read_text(encoding="utf-8"))
    pending: list[Path] = []
    for member in root_manifest.get("workspace", {}).get("members", []):
        pending.append((root / member / "Cargo.toml").resolve())
    seen: set[Path] = set()

    def collect_path_deps(manifest_dir: Path, table: dict) -> None:
        for section in ("dependencies", "dev-dependencies", "build-dependencies"):
            for spec in table.get(section, {}).values():
                if isinstance(spec, dict) and "path" in spec:
                    pending.append((manifest_dir / spec["path"] / "Cargo.toml").resolve())
        for target_table in table.get("target", {}).values():
            if isinstance(target_table, dict):
                collect_path_deps(manifest_dir, target_table)

    collect_path_deps(root, root_manifest.get("workspace", {}))
    for patch_group in root_manifest.get("patch", {}).values():
        if isinstance(patch_group, dict):
            for spec in patch_group.values():
                if isinstance(spec, dict) and "path" in spec:
                    pending.append((root / spec["path"] / "Cargo.toml").resolve())

    while pending:
        manifest_path = pending.pop()
        if manifest_path in seen or not manifest_path.is_file():
            continue
        seen.add(manifest_path)
        data = tomllib.loads(manifest_path.read_text(encoding="utf-8"))
        pkg = data.get("package", {})
        if "name" in pkg:
            names.add(pkg["name"])
        collect_path_deps(manifest_path.parent, data)
    return names


def check_sources(packages, allowed_git: set[str], local_packages: set[str]):
    errors = []
    git = set()
    registry = "registry+https://github.com/rust-lang/crates.io-index"
    for package in packages:
        source = package.get("source")
        if source is None:
            if package["name"] not in local_packages:
                errors.append(package["name"] + ": missing source for package not declared as a local workspace/path crate")
            continue
        if source == registry:
            if not re.fullmatch("[0-9a-f]{64}", package.get("checksum", "")):
                errors.append(package["name"] + ": missing or malformed registry checksum")
        elif source.startswith("git+"):
            url, _, commit = source.partition("#")
            base_url = url.removeprefix("git+").split("?")[0]
            git.add("git+" + base_url)
            if normalize_git_url(base_url) not in allowed_git:
                errors.append(package["name"] + f": git source {base_url} is not listed in deny.toml allow-git")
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
    offline = "--offline" in sys.argv[1:]
    lock = (ROOT / "Cargo.lock").read_bytes()
    packages = tomllib.loads(lock.decode())["package"]
    allowed_git = load_allowed_git_urls(ROOT)
    local_packages = load_local_package_names(ROOT)
    errors = check_sources(packages, allowed_git, local_packages)
    print(f"Checked {len(packages)} workspace lock entries ({len(local_packages)} local crates, {len(allowed_git)} allowed git repos)", flush=True)
    commands = (
        ["cargo", "audit", "--no-fetch"] if offline else ["cargo", "audit"],
        ["cargo", "deny", "--locked", "--offline", "check"] if offline else ["cargo", "deny", "--locked", "check"],
    )
    for command in commands:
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
