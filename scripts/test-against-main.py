#!/usr/bin/env python3
"""Test blueprints against local main checkouts of Signals & Sorcery component crates.

Applies Cargo `[patch.crates-io]` overrides strictly via `--config` flags and restores
`Cargo.lock` byte-for-byte after running, so neither `Cargo.toml` nor `Cargo.lock` is
left modified in the working tree.
"""

from __future__ import annotations

import argparse
import os
from pathlib import Path
import re
import subprocess
import sys
from typing import Dict, Iterable, List, Optional, Sequence, Tuple

# Default mapping from GitHub repository directory name -> crates.io package name(s)
# checked when auto-discovering sibling component checkouts.
DEFAULT_REPO_CRATES: Dict[str, List[str]] = {
    "aethergate-audio-platform": [
        "aethergate",
        "aethergate-cpal",
        "aethergate-web",
    ],
    "cantrips-audio-dsp": ["cantrips", "cantrips-synth"],
    "leyline-audio-graph": ["leyline-audio-graph"],
    "orrery-musical-time": ["orrery-time"],
    "procession-timeline-engine": ["procession"],
    "runecraft-audio-core": [
        "runecraft-contracts",
        "runecraft-core",
        "runecraft-ipc",
        "runecraft-log",
        "runecraft-rt",
    ],
    "runepact-contract": ["runepact", "runepact-reader", "runepact-writer"],
    "scriptorium-audio-media": [
        "scriptorium-codec",
        "scriptorium-midi",
        "scriptorium-record",
        "scriptorium-stream",
    ],
    "summoner-plugin-host": [
        "summoner",
        "summoner-proto",
        "summoner-rt",
        "summoner-scan",
        "summoner-testkit",
    ],
    "tapestry-session-model": ["tapestry-store"],
    "wayfinder-interactive-music": ["wayfinder-music"],
}

PACKAGE_NAME_RE = re.compile(r'^\s*name\s*=\s*"([^"]+)"\s*$', re.MULTILINE)
SECTION_RE = re.compile(r"^\s*\[([^\]]+)\]\s*$", re.MULTILINE)


def _read_package_name(cargo_toml: Path) -> Optional[str]:
    text = cargo_toml.read_text(encoding="utf-8")
    # Only consider [package] section so we never pick up [[bin]] or [lib] names.
    in_package = False
    for line in text.splitlines():
        m_sec = SECTION_RE.match(line)
        if m_sec:
            in_package = m_sec.group(1).strip() == "package"
            continue
        if in_package:
            m_name = re.match(r'^\s*name\s*=\s*"([^"]+)"\s*$', line)
            if m_name:
                return m_name.group(1)
    return None


def discover_crates_in_repo(repo_dir: Path) -> Dict[str, Path]:
    """Return `{crate_name: crate_dir}` for crates found at `repo_dir` or `repo_dir/crates/*`."""
    found: Dict[str, Path] = {}
    candidates: List[Path] = []
    if (repo_dir / "Cargo.toml").is_file():
        candidates.append(repo_dir)
    crates_sub = repo_dir / "crates"
    if crates_sub.is_dir():
        for child in sorted(crates_sub.iterdir()):
            if child.is_dir() and (child / "Cargo.toml").is_file():
                candidates.append(child)
    for cdir in candidates:
        pkg = _read_package_name(cdir / "Cargo.toml")
        if pkg:
            found[pkg] = cdir.resolve()
    return found


def resolve_patches(
    repos_dir: Optional[Path] = None,
    explicit_repos: Sequence[str] = (),
) -> Dict[str, Path]:
    """Resolve `{crate_name: absolute_path}` patch overrides from args."""
    patches: Dict[str, Path] = {}

    if repos_dir is not None:
        base = repos_dir.expanduser().resolve()
        if base.is_dir():
            for child in sorted(base.iterdir()):
                if not child.is_dir():
                    continue
                if child.name in DEFAULT_REPO_CRATES:
                    allowed = set(DEFAULT_REPO_CRATES[child.name])
                    for name, cpath in discover_crates_in_repo(child).items():
                        if name in allowed:
                            patches[name] = cpath

    for spec in explicit_repos:
        if "=" not in spec:
            raise ValueError(f"Expected <crate-or-repo>=<path>, got: {spec!r}")
        key, raw_path = spec.split("=", 1)
        key = key.strip()
        target = Path(raw_path).expanduser().resolve()
        if not target.is_dir():
            raise ValueError(f"Local path does not exist or is not a directory: {target}")
        discovered = discover_crates_in_repo(target)
        if key in discovered:
            patches[key] = discovered[key]
        elif (target / "Cargo.toml").is_file() and _read_package_name(target / "Cargo.toml") == key:
            patches[key] = target
        elif key in DEFAULT_REPO_CRATES:
            allowed = set(DEFAULT_REPO_CRATES[key])
            matched = {k: v for k, v in discovered.items() if k in allowed}
            if not matched:
                raise ValueError(f"No matching crates for repo {key!r} under {target}")
            patches.update(matched)
        elif discovered:
            # Explicit crate alias -> repo root containing that crate.
            raise ValueError(
                f"Crate {key!r} not found under {target} (found: {', '.join(sorted(discovered))})"
            )
        else:
            raise ValueError(f"No Cargo.toml found under {target}")

    return dict(sorted(patches.items()))


def _toml_quote_path(path: Path) -> str:
    return str(path).replace("\\", "/").replace('"', '\\"')


def build_patch_args(patches: Dict[str, Path]) -> List[str]:
    args: List[str] = []
    for crate, path in sorted(patches.items()):
        args.extend(["--config", f'patch.crates-io.{crate}.path="{_toml_quote_path(path)}"'])
    return args


def build_commands(
    patches: Dict[str, Path],
    blueprints: Sequence[str] = (),
    release: bool = False,
    self_test: bool = False,
) -> List[List[str]]:
    patch_args = build_patch_args(patches)
    commands: List[List[str]] = []

    test_cmd = ["cargo", "test"] + patch_args
    if blueprints:
        for bp in blueprints:
            test_cmd.extend(["-p", bp])
    else:
        test_cmd.append("--workspace")
    if release:
        test_cmd.append("--release")
    commands.append(test_cmd)

    if self_test:
        for bp in blueprints:
            cmd = ["cargo", "run"] + patch_args
            if release:
                cmd.append("--release")
            cmd.extend(["-p", bp, "--", "--self-test"])
            commands.append(cmd)

    return commands


def run_with_lockfile_guard(
    root: Path,
    commands: Iterable[Sequence[str]],
    dry_run: bool = False,
) -> int:
    lock_path = root / "Cargo.lock"
    saved_lock: Optional[bytes] = lock_path.read_bytes() if lock_path.is_file() else None
    try:
        for cmd in commands:
            print("+", " ".join(cmd), flush=True)
            if dry_run:
                continue
            proc = subprocess.run(cmd, cwd=root)
            if proc.returncode != 0:
                return proc.returncode
        return 0
    finally:
        if not dry_run:
            if saved_lock is not None:
                if not lock_path.is_file() or lock_path.read_bytes() != saved_lock:
                    lock_path.write_bytes(saved_lock)
            elif lock_path.is_file():
                lock_path.unlink()


def parse_args(argv: Sequence[str]) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description="Run blueprint tests against local main checkouts without touching Cargo.toml or Cargo.lock."
    )
    parser.add_argument(
        "--repos-dir",
        type=Path,
        default=None,
        help="Directory containing sibling Signals & Sorcery component repo checkouts.",
    )
    parser.add_argument(
        "--repo",
        action="append",
        default=[],
        metavar="NAME=PATH",
        help="Explicit crate or repo override (repeatable), e.g. --repo leyline-audio-graph=../leyline-audio-graph",
    )
    parser.add_argument(
        "--blueprint",
        action="append",
        default=[],
        metavar="PKG",
        help="Blueprint package name to test (repeatable; defaults to --workspace).",
    )
    parser.add_argument("--release", action="store_true", help="Build and test in --release mode.")
    parser.add_argument(
        "--self-test",
        action="store_true",
        help="Also run `-- --self-test` for each explicitly named --blueprint.",
    )
    parser.add_argument(
        "--dry-run",
        action="store_true",
        help="Print the cargo commands that would run without executing them.",
    )
    parser.add_argument(
        "--workspace-root",
        type=Path,
        default=Path(__file__).resolve().parent.parent,
        help="Path to the blueprints workspace root (defaults to repo root).",
    )
    return parser.parse_args(argv)


def main(argv: Sequence[str] | None = None) -> int:
    ns = parse_args(sys.argv[1:] if argv is None else argv)
    try:
        patches = resolve_patches(repos_dir=ns.repos_dir, explicit_repos=ns.repo)
    except ValueError as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 2
    commands = build_commands(
        patches=patches,
        blueprints=ns.blueprint,
        release=ns.release,
        self_test=ns.self_test,
    )
    return run_with_lockfile_guard(ns.workspace_root.resolve(), commands, dry_run=ns.dry_run)


if __name__ == "__main__":
    raise SystemExit(main())
