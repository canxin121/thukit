#!/usr/bin/env python3
"""Single-process fresh-login backend verification; never exports credentials.

Use --status to inspect the sanitized ledger without compiling or logging in.
Real requests pass through Rust CampusHttpTransport and its shared request gate.
"""
from __future__ import annotations

import argparse
import fcntl
import getpass
import json
import os
from pathlib import Path
from tsinghua_kit_source import rust_root
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
STATE = ROOT / ".local/backend-live-fresh"
TARGET = ROOT / "rust/target/backend-check"
CASES = (
    "identity_session", "portal_bootstrap", "learn_courses", "learn_todos", "info_news",
    "registrar_schedule", "registrar_grades", "registrar_exams", "library_area_tree",
    "classroom_buildings", "electricity_remainder", "campus_card_account",
    "campus_card_transactions", "overview_live_inputs",
)


def read_ledger(path: Path) -> dict:
    """Malformed evidence must stop a run, never silently reset passed cases."""
    if not path.exists():
        return {"schema": 1, "cases": {}}
    ledger = json.loads(path.read_text())
    if not isinstance(ledger, dict) or ledger.get("schema") != 1 or not isinstance(ledger.get("cases"), dict):
        raise ValueError("Invalid ledger; refusing to discard recorded tests")
    for case, item in ledger["cases"].items():
        if case not in CASES or not isinstance(item, dict):
            raise ValueError("Unknown case or invalid record")
        if item.get("status") not in {"passed", "failed", "blocked", "new", "unknown"}:
            raise ValueError("Unknown result state")
        if type(item.get("attempts")) is not int or not 0 <= item["attempts"] <= 2**32 - 1:
            raise ValueError("Invalid attempt count")
        if not isinstance(item.get("updated_at"), str):
            raise ValueError("Missing evidence timestamp")
    if ledger["cases"] and not isinstance(ledger.get("updated_at"), str):
        raise ValueError("Missing ledger timestamp")
    return ledger


def pending_cases(ledger: dict, requested: list[str] | None) -> list[str]:
    requested = list(dict.fromkeys(requested or CASES))
    if any(case not in CASES for case in requested):
        raise ValueError("Unknown requested case")
    return [case for case in requested if ledger["cases"].get(case, {}).get("status") != "passed"]


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--status", action="store_true")
    parser.add_argument("--plan", action="store_true", help="List pending basic-read checks without login")
    parser.add_argument("--build-only", action="store_true")
    parser.add_argument("--credentials-stdin", action="store_true", help="Read account, password, and optional one-time code; do not echo secrets")
    parser.add_argument("--send-wechat-once", action="store_true", help="After an explicit fresh-login WeChat challenge, send one verification code only")
    parser.add_argument("--case", action="append", choices=CASES)
    parser.add_argument("--device-cache-path", default=str(STATE / "cache.json"))
    args = parser.parse_args()
    STATE.mkdir(parents=True, exist_ok=True, mode=0o700)
    ledger_path = STATE / "results.json"
    with (STATE / "runner.lock").open("a+") as lock:
        try:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            print("Another fresh backend run is active; no requests started.", file=sys.stderr)
            return 2
        ledger = read_ledger(ledger_path)
        if args.status:
            print(json.dumps(ledger, indent=2, ensure_ascii=False))
            return 0
        selected = pending_cases(ledger, args.case)
        if args.plan:
            interval = os.environ.get("THUDO_REQUEST_INTERVAL_MS") or os.environ.get("SHUIMULI_REQUEST_INTERVAL_MS") or os.environ.get("THYOU_REQUEST_INTERVAL_MS")
            interval_ms = int(interval) if interval and interval.isdigit() else None
            print(json.dumps({"scope": "basic_read_smoke_not_full_function_acceptance",
                              "pending": selected,
                              "skipped_passed": [case for case in (args.case or CASES)
                                                 if case not in selected],
                              "fresh_login_required": bool(selected),
                              "request_interval_ms": interval_ms,
                              "automatic_second_factor": False}, indent=2))
            return 0
        if not selected:
            print("All selected cases already passed; no login or requests started.")
            return 0
        host = next(line[6:] for line in subprocess.check_output(["rustc", "-vV"], text=True).splitlines()
                    if line.startswith("host: "))
        build = subprocess.run([
            "cargo", "build", "--offline", "--locked", "--manifest-path", str(rust_root() / "Cargo.toml"),
            "--example", "backend_live", "--features", "terminal-check", "--target", host,
            "--target-dir", str(TARGET),
        ], cwd=ROOT, text=True, capture_output=True, timeout=1200)
        (STATE / "build.log").write_text(build.stdout + build.stderr)
        if build.returncode:
            print(build.stderr[-12000:], file=sys.stderr)
            return build.returncode
        if args.build_only:
            print("Backend-only verifier compiled; no login or requests performed.")
            return 0
        if args.credentials_stdin:
            username = getpass.getpass("校园账号（不回显）: ")
            password = getpass.getpass("校园密码（不回显）: ")
            verification_code = getpass.getpass("已获得验证码（可选，不回显）: ")
        else:
            username = input("校园账号: ").strip()
            password = getpass.getpass("校园密码（不回显）: ")
            verification_code = getpass.getpass("微信验证码（预输入，不回显，可直接留空）: ")
        if not username or not password or len(username) > 128 or len(password) > 4096:
            print("Credentials missing or invalid; no requests performed.", file=sys.stderr)
            return 2
        env = os.environ.copy()
        binary = TARGET / host / "debug/examples/backend_live"
        command = [str(binary), str(ledger_path), ",".join(selected), args.device_cache_path]
        if args.send_wechat_once:
            command.append("send_wechat_once")
        process = subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                   stderr=subprocess.DEVNULL, text=True, bufsize=1,
                                   env=env, cwd=ROOT)
        process.stdin.write(username + "\n" + password + "\n" + verification_code + "\n")
        process.stdin.flush()
        del username, password, verification_code
        output_lines = []
        for line in process.stdout:
            print(line, end="")
            output_lines.append(line)
            if args.send_wechat_once and '"state":"second_factor_code_requested"' in line:
                verification_code = getpass.getpass("微信验证码（不回显）: ")
                process.stdin.write(verification_code + "\n")
                process.stdin.flush()
                del verification_code
        result_code = process.wait(timeout=1800)
        result = subprocess.CompletedProcess(process.args, result_code, "".join(output_lines))
        # The Rust executable emits only fixed status/diagnostic objects.
        (STATE / "last-run.jsonl").write_text(result.stdout)
        print(result.stdout, end="")
        return result.returncode


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except (OSError, ValueError, RuntimeError, subprocess.SubprocessError):
        print("Backend verifier stopped safely; no automatic retry.", file=sys.stderr)
        raise SystemExit(2)
