#!/usr/bin/env python3
"""Build and run thukit-check. Credentials from env go only to the Rust verifier,
never to Cargo, build logs, or argv."""
from pathlib import Path
from thukit_source import rust_root
import fcntl
import hashlib
import json
import os
import subprocess
import sys
import termios
import time

ROOT = Path(__file__).resolve().parents[1]
TARGET = ROOT / 'rust/target/backend-check'
STATE = ROOT / '.local/backend-check-build'

CREDENTIAL_KEYS = (
    'THUKIT_USERNAME',
    'THUKIT_PASSWORD',
    'THUKIT_USEREG_USERNAME',
    'THUKIT_USEREG_PASSWORD',
    'THYOU_USERNAME',
    'THYOU_PASSWORD',
)


def source_revision() -> str:
    """Fingerprint compiled Rust and embedded source-owned JSON policies."""
    digest = hashlib.sha256()
    source = rust_root()
    roots = [source / 'src', source / 'examples', source / 'crates']
    inputs = sorted({
        path for root in roots if root.exists() for path in root.rglob('*')
        if path.is_file() and path.suffix in {'.rs', '.json'}
    })
    manifests = [
        source / 'Cargo.toml',
        source / 'Cargo.lock',
        *source.joinpath('crates').rglob('Cargo.toml'),
    ]
    for path in inputs + sorted(set(manifests)):
        digest.update(str(path.relative_to(source)).encode())
        digest.update(path.read_bytes())
    return digest.hexdigest()


def take_runtime_credentials(args, environment):
    """Strip credentials from build env; pass them only to the verifier."""
    values = {key: environment.pop(key) for key in CREDENTIAL_KEYS if key in environment}
    if any(flag in args for flag in ('--help', '-h')):
        return {}
    return values


def main() -> int:
    args = sys.argv[1:]
    runtime_credentials = take_runtime_credentials(args, os.environ)

    STATE.mkdir(mode=0o700, parents=True, exist_ok=True)
    if STATE.is_symlink():
        raise OSError('Unsafe build directory')

    with (STATE / 'build.lock').open('a+') as lock:
        try:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            print('已有后端验收构建正在进行；未启动新进程。', file=sys.stderr)
            return 2

        host = next(
            line[6:]
            for line in subprocess.check_output(['rustc', '-vV'], text=True).splitlines()
            if line.startswith('host: ')
        )
        manifest = rust_root() / 'Cargo.toml'
        command = [
            'cargo', 'build', '--locked',
            '--manifest-path', str(manifest),
            '--bin', 'thukit-check',
            '--features', 'terminal-check',
            '--target', host,
            '--target-dir', str(TARGET),
        ]
        print('检查并构建当前版本的 Rust 验收程序…', flush=True)
        revision = source_revision()
        environment = os.environ.copy()
        environment['THUKIT_BUILD_REVISION'] = revision
        build_started = time.perf_counter_ns()
        with (STATE / 'build.log').open('w') as log:
            result = subprocess.run(
                command, cwd=ROOT, env=environment,
                stdout=log, stderr=subprocess.STDOUT, timeout=1200,
            )
        build_duration_us = (time.perf_counter_ns() - build_started) // 1000
        (STATE / 'build-result.json').write_text(json.dumps({
            'returncode': result.returncode,
            'target': host,
            'source_revision': revision,
            'build_duration_us': build_duration_us,
            'clock': 'monotonic',
        }, indent=2) + '\n')
        print(f'构建耗时 {build_duration_us / 1_000_000:.3f}s（不计入接口测速）。', flush=True)
        if result.returncode:
            print('构建失败，未运行旧二进制。详情：' + str(STATE / 'build.log'), file=sys.stderr)
            return 2

    binary = TARGET / host / 'debug' / ('thukit-check.exe' if os.name == 'nt' else 'thukit-check')
    env = dict(os.environ)
    env.update(runtime_credentials)
    runtime_credentials.clear()

    original_terminal = termios.tcgetattr(sys.stdin.fileno()) if sys.stdin.isatty() else None
    process = subprocess.Popen([str(binary), *args], cwd=ROOT, env=env)
    for key in CREDENTIAL_KEYS:
        env.pop(key, None)
    try:
        return process.wait()
    except KeyboardInterrupt:
        try:
            process.wait(timeout=3)
        except subprocess.TimeoutExpired:
            process.terminate()
            try:
                process.wait(timeout=3)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait()
        print('\n已中止：不会继续登录或重试。未完成的检查不算通过。', file=sys.stderr)
        return 130
    finally:
        if original_terminal is not None:
            try:
                termios.tcsetattr(sys.stdin.fileno(), termios.TCSANOW, original_terminal)
            except termios.error:
                print('终端属性恢复失败，可在终端执行 stty sane。', file=sys.stderr)


if __name__ == '__main__':
    try:
        raise SystemExit(main())
    except KeyboardInterrupt:
        print('\n用户中止；没有自动重试。', file=sys.stderr)
        raise SystemExit(130)
    except (OSError, ValueError, RuntimeError, StopIteration, subprocess.SubprocessError):
        print('验收启动器安全停止；请检查构建日志。', file=sys.stderr)
        raise SystemExit(2)
