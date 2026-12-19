"""Prints Cargo.lock crate count and duplicate versions, optionally compared against a git ref.

    python scripts/deps_report.py                     # current Cargo.lock only
    python scripts/deps_report.py --base origin/main  # diff against base ref

Used by CI (issue 3141) so dependency growth and duplicate crate versions are visible on pull
requests without requiring a Rust build. Writes Markdown to GITHUB_STEP_SUMMARY when set.
"""
import argparse
import os
import pathlib
import subprocess
import sys
import tomllib
from collections import defaultdict

sys.stdout.reconfigure(encoding="utf-8")

ROOT = pathlib.Path(__file__).resolve().parent.parent


def parse_lock(text: str) -> dict[str, list[str]]:
    data = tomllib.loads(text)
    pkgs: dict[str, list[str]] = defaultdict(list)
    for p in data.get("package", []):
        if "source" not in p:
            continue
        pkgs[p["name"]].append(p["version"])
    for name in pkgs:
        pkgs[name].sort()
    return dict(pkgs)


def duplicates(pkgs: dict[str, list[str]]) -> dict[str, list[str]]:
    return {name: sorted(set(vs)) for name, vs in pkgs.items() if len(set(vs)) > 1}


def total_entries(pkgs: dict[str, list[str]]) -> int:
    return sum(len(vs) for vs in pkgs.values())


def fmt_delta(now: int, before: int | None) -> str:
    if before is None:
        return str(now)
    diff = now - before
    if diff == 0:
        return f"{now} (no change)"
    sign = "+" if diff > 0 else ""
    return f"{now} ({sign}{diff})"


def read_git_lock(ref: str) -> str | None:
    res = subprocess.run(
        ["git", "show", f"{ref}:Cargo.lock"],
        cwd=ROOT,
        capture_output=True,
        text=True,
        encoding="utf-8",
    )
    if res.returncode != 0:
        return None
    return res.stdout


def build_report(head: dict[str, list[str]], base: dict[str, list[str]] | None, base_label: str | None) -> str:
    head_total = total_entries(head)
    head_unique = len(head)
    head_dups = duplicates(head)

    base_total = total_entries(base) if base is not None else None
    base_unique = len(base) if base is not None else None
    base_dups = duplicates(base) if base is not None else None

    lines = ["## Cargo.lock dependency report"]
    if base is not None and base_label:
        lines.append(f"Compared against `{base_label}`:")
    lines.append("")
    lines.append(f"- **Total crates:** {fmt_delta(head_total, base_total)}")
    lines.append(f"- **Unique crates:** {fmt_delta(head_unique, base_unique)}")
    lines.append(f"- **Duplicate crate names:** {fmt_delta(len(head_dups), len(base_dups) if base_dups is not None else None)}")

    if base is not None:
        head_pairs = {(n, v) for n, vs in head.items() for v in vs}
        base_pairs = {(n, v) for n, vs in base.items() for v in vs}
        added = sorted(head_pairs - base_pairs)
        removed = sorted(base_pairs - head_pairs)

        new_dups = sorted(
            (n, vs)
            for n, vs in head_dups.items()
            if n not in base_dups or len(vs) > len(base_dups[n])
        )
        resolved_dups = sorted(
            (n, base_dups[n])
            for n in base_dups
            if n not in head_dups or len(head_dups[n]) < len(base_dups[n])
        )

        if added:
            lines.append("")
            lines.append(f"### Added ({len(added)})")
            for n, v in added:
                lines.append(f"- `{n} {v}`")
        if removed:
            lines.append("")
            lines.append(f"### Removed ({len(removed)})")
            for n, v in removed:
                lines.append(f"- `{n} {v}`")
        if new_dups:
            lines.append("")
            lines.append(f"### New or increased duplicate versions ({len(new_dups)})")
            for n, vs in new_dups:
                lines.append(f"- `{n}`: {', '.join(vs)}")
        if resolved_dups:
            lines.append("")
            lines.append(f"### Resolved or reduced duplicate versions ({len(resolved_dups)})")
            for n, vs in resolved_dups:
                now = head_dups.get(n, head.get(n, []))
                lines.append(f"- `{n}`: {', '.join(vs)} -> {', '.join(now) if now else 'removed'}")

    lines.append("")
    lines.append(f"<details><summary>All duplicate versions ({len(head_dups)})</summary>")
    lines.append("")
    for n in sorted(head_dups):
        lines.append(f"- `{n}`: {', '.join(head_dups[n])}")
    lines.append("")
    lines.append("</details>")
    return "\n".join(lines) + "\n"


def main() -> int:
    ap = argparse.ArgumentParser(description="Report Cargo.lock crate counts and duplicate versions.")
    ap.add_argument("--base", help="Git ref to compare Cargo.lock against (e.g. origin/main)")
    ap.add_argument("--lock", default=str(ROOT / "Cargo.lock"), help="Path to Cargo.lock")
    args = ap.parse_args()

    head = parse_lock(pathlib.Path(args.lock).read_text(encoding="utf-8"))
    base = None
    if args.base:
        text = read_git_lock(args.base)
        if text is None:
            print(f"warning: could not read Cargo.lock from {args.base}; printing current state only", file=sys.stderr)
        else:
            base = parse_lock(text)

    report = build_report(head, base, args.base)
    print(report, end="")

    summary_path = os.environ.get("GITHUB_STEP_SUMMARY")
    if summary_path:
        with open(summary_path, "a", encoding="utf-8") as f:
            f.write(report)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
