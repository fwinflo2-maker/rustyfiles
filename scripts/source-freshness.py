#!/usr/bin/env python3
"""Keep Cargo's mtime-based freshness checks correct after ZIP overlays."""
import hashlib
import json
import os
from pathlib import Path

root = Path(__file__).resolve().parent.parent
target = Path(os.environ.get("CARGO_TARGET_DIR", root / "target"))
target.mkdir(parents=True, exist_ok=True)
stamp = target / ".zorin-source-hashes.json"
# On the first upgrade from old ZIPs, only invalidate local files that
# changed during the Linux port. Cargo registry/git dependencies stay cached.
initial = set(['crates/rf-app/src/actions.rs', 'crates/rf-app/src/ctx_menu.rs', 'crates/rf-app/src/folder_view.rs', 'crates/rf-app/src/last_window.rs', 'crates/rf-app/src/lib.rs', 'crates/rf-app/src/look/window.rs', 'crates/rf-app/src/settings_view.rs', 'crates/rf-app/src/sidebar_tree.rs', 'crates/rf-app/src/suggest.rs', 'crates/rf-app/src/theme.rs', 'crates/rf-linux/src/chooser.py', 'crates/rf-linux/src/lib.rs', 'crates/rf-linux/src/stubs.rs', 'crates/rf-linux/src/openwith.py', 'crates/rf-app/src/workspace.rs', 'crates/rf-app/src/linux_material.rs', 'crates/rf-linux/src/filemanager1.py'])
initial.update(("crates/rf-app/src/picker.rs", "crates/rf-linux/src/portal_config.py", "crates/rf-linux/src/portal_backend.py"))
try:
    old = json.loads(stamp.read_text())
    if not isinstance(old, dict):
        raise ValueError("invalid snapshot")
except (OSError, ValueError):
    old = None

paths = [root / "Cargo.toml", root / "Cargo.lock"]
for directory in ("crates", "tools", "vendor"):
    for folder, dirs, files in os.walk(root / directory):
        dirs[:] = [d for d in dirs if d not in ("target", ".git", "__pycache__")]
        paths.extend(Path(folder) / file for file in files)
now = {}
count = 0
for path in paths:
    if not path.is_file() or path.is_symlink():
        continue
    relative = path.relative_to(root).as_posix()
    digest = hashlib.sha256(path.read_bytes()).hexdigest()
    now[relative] = digest
    if (old is None and relative in initial) or (old is not None and old.get(relative) != digest):
        os.utime(path, None)
        count += 1
# A removed input must invalidate its crate as well.
if old is not None:
    for relative in sorted(set(old) - set(now)):
        parent = (root / relative).parent
        while parent != root:
            manifest = parent / "Cargo.toml"
            if manifest.is_file():
                os.utime(manifest, None)
                count += 1
                break
            parent = parent.parent
tmp = stamp.with_suffix(".tmp")
tmp.write_text(json.dumps(now, sort_keys=True))
tmp.replace(stamp)
print(f"[Source] {count} ficheiro(s) actualizado(s); cache target preservada.")
