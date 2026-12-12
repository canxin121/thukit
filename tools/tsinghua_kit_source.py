"""Resolve the Rust workspace owned by this TsinghuaKit checkout."""

from __future__ import annotations

from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parents[1]


def repository_root() -> Path:
    if not (ROOT / "rust" / "Cargo.toml").is_file():
        raise RuntimeError("TsinghuaKit checkout is missing its Rust workspace")
    return ROOT


def rust_root() -> Path:
    return repository_root() / "rust"


if __name__ == "__main__":
    if sys.argv[1:] not in ([], ["--print-root"], ["--print-rust-root"]):
        raise SystemExit("usage: python3 tools/tsinghua_kit_source.py [--print-root|--print-rust-root]")
    path = rust_root() if sys.argv[1:] == ["--print-rust-root"] else repository_root()
    print(path)
