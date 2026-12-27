#!/usr/bin/env python3
"""Build MarkBay's native distribution artifacts on the current operating system.

The script drives the Dioxus CLI (``dx bundle``), copies the finished installers
to ``dist/`` under normalized names, and writes a SHA-256 checksum file.
Run it once on macOS, once on Windows, and once on Linux to cover every
supported platform. Cross-OS packaging is not possible; use a runner or VM for
each operating system.

Requirements:
  * Python 3.9+
  * A Rust toolchain (Cargo, rustc)
  * The Dioxus CLI version pinned by Cargo.lock, on PATH or passed with --dx

Example:
  cargo install --locked dioxus-cli --version 0.7.10
  python3 scripts/build_dist.py
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
PACKAGE_NAME = "markbay"
PRODUCT_NAME = "MarkBay"

# These are passed to `dx bundle --package-types`. Only package formats that
# can be built natively on each OS are listed here.
PACKAGE_TYPES = {
    "macos": ("macos", "dmg"),
    "windows": ("nsis",),
    "linux": ("appimage", "deb"),
}

# The final files copied into dist/, in addition to the checksum file. Other
# files emitted by Dioxus (for example the intermediate .app directory or the
# NSIS staging directory) are deliberately not published.
ARTIFACT_SUFFIXES = {
    "macos": (".dmg",),
    "windows": (".exe",),
    "linux": (".AppImage", ".deb"),
}


class BuildError(RuntimeError):
    """A user-facing build failure."""


def log(message: str) -> None:
    print(f"==> {message}", flush=True)


def run_checked(
    command: list[str],
    *,
    cwd: Path = REPO_ROOT,
    capture: bool = False,
    env: dict[str, str] | None = None,
) -> subprocess.CompletedProcess[str]:
    """Run a command, turning a missing executable into a readable error."""
    try:
        return subprocess.run(
            command,
            cwd=cwd,
            env=env,
            text=True,
            encoding="utf-8",
            errors="replace",
            check=False,
            stdout=subprocess.PIPE if capture else None,
            stderr=subprocess.PIPE if capture else None,
        )
    except FileNotFoundError as error:
        raise BuildError(
            f"Required command {command[0]!r} was not found. Is it installed and on PATH?"
        ) from error


def rust_host_target() -> str:
    """Return the rustc host target triple, for example aarch64-apple-darwin."""
    rustc = shutil.which("rustc")
    if rustc is None:
        raise BuildError("rustc was not found on PATH. Install a Rust toolchain first.")

    result = run_checked([rustc, "-vV"], capture=True)
    if result.returncode != 0:
        raise BuildError(f"Could not query the Rust toolchain:\n{result.stderr.strip()}")
    match = re.search(r"^host: (\S+)\s*$", result.stdout, re.MULTILINE)
    if match is None:
        raise BuildError(f"Could not determine the Rust host triple from:\n{result.stdout}")
    return match.group(1)


def platform_from_target(target: str) -> str:
    """Map a Rust target triple to a release platform name."""
    if target.endswith("-apple-darwin"):
        return "macos"
    if "windows" in target.split("-"):
        return "windows"
    if "linux" in target.split("-"):
        return "linux"
    raise BuildError(
        f"Unsupported target {target!r}. Supported desktop targets are macOS, Windows, and Linux."
    )


def arch_from_target(target: str) -> str:
    """Return the architecture prefix of a Rust target triple."""
    return target.split("-", 1)[0]


def package_version(cargo: str) -> str:
    """Read the MarkBay package version from Cargo metadata."""
    result = run_checked(
        [cargo, "metadata", "--locked", "--no-deps", "--format-version", "1"],
        capture=True,
    )
    if result.returncode != 0:
        details = result.stderr.strip() or result.stdout.strip()
        raise BuildError(f"cargo metadata failed:\n{details}")

    try:
        metadata = json.loads(result.stdout)
    except json.JSONDecodeError as error:
        raise BuildError(f"Cargo returned invalid metadata: {error}") from error

    packages = [pkg for pkg in metadata.get("packages", []) if pkg.get("name") == PACKAGE_NAME]
    if len(packages) != 1:
        raise BuildError(f"Expected one workspace package named {PACKAGE_NAME!r}.")
    return str(packages[0]["version"])


def locked_dioxus_version() -> str | None:
    """Read the dioxus crate version from Cargo.lock, if it can be found."""
    lock_path = REPO_ROOT / "Cargo.lock"
    try:
        lock_text = lock_path.read_text(encoding="utf-8")
    except OSError as error:
        raise BuildError(f"Could not read {lock_path}: {error}") from error

    for block in lock_text.split("[[package]]")[1:]:
        name = re.search(r'^name = "([^"]+)"$', block, re.MULTILINE)
        if name is None or name.group(1) != "dioxus":
            continue
        version = re.search(r'^version = "([^"]+)"$', block, re.MULTILINE)
        if version is not None:
            return version.group(1)
    return None


def dioxus_install_hint() -> str:
    """Return the cargo command that installs the locked Dioxus CLI version."""
    required = locked_dioxus_version()
    if required is None:
        return "cargo install --locked dioxus-cli"
    return f"cargo install --locked dioxus-cli --version {required}"


def find_dioxus_cli(explicit: str | None) -> Path:
    """Locate dx, accepting a path supplied via --dx or one found on PATH."""
    if explicit:
        candidate = Path(explicit).expanduser()
        if candidate.is_dir():
            candidate = candidate / ("dx.exe" if os.name == "nt" else "dx")
        if not candidate.is_file():
            raise BuildError(f"Dioxus CLI not found at {candidate}.")
        return candidate.resolve()

    found = shutil.which("dx")
    if found is None:
        raise BuildError(
            "Dioxus CLI (dx) was not found on PATH. Install the version pinned by "
            f"Cargo.lock, for example:\n  {dioxus_install_hint()}\n"
            "or point to it with --dx /path/to/dx."
        )
    return Path(found).resolve()


def check_dioxus_cli(dx: Path) -> str:
    """Verify that dx is Dioxus CLI and that its version matches the crate."""
    result = run_checked([str(dx), "--version"], capture=True)
    output = (result.stdout or result.stderr).strip()
    match = re.search(r"\bdioxus\s+([0-9][^\s]*)", output, re.IGNORECASE)
    if result.returncode != 0 or match is None:
        raise BuildError(
            f"{dx} is not a usable Dioxus CLI "
            f"(dx --version exited with {result.returncode} without a Dioxus version).\n"
            "Another program named dx may be shadowing it. Install the Dioxus CLI and pass "
            f"its path with --dx if needed:\n  {dioxus_install_hint()}"
        )

    found = match.group(1)
    required = locked_dioxus_version()
    if required is not None and found != required:
        raise BuildError(
            f"Dioxus CLI {found} does not match the locked dioxus crate version {required}.\n"
            f"Install the matching CLI instead:\n  {dioxus_install_hint()}"
        )
    return found


def final_artifact_name(version: str, platform: str, arch: str, suffix: str) -> str:
    """Build the consistent, release-friendly asset filename for one artifact."""
    base = f"{PRODUCT_NAME}-{version}-{platform}-{arch}"
    if suffix == ".exe":
        return f"{base}-setup.exe"
    return f"{base}{suffix}"


def sha256_file(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for chunk in iter(lambda: handle.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def collect_artifacts(stage: Path, platform: str) -> list[tuple[Path, str]]:
    """Match Dioxus's output files to the suffixes we asked it to build."""
    if not stage.is_dir():
        raise BuildError(f"Dioxus did not create the expected output directory: {stage}")

    entries = list(stage.iterdir())
    artifacts: list[tuple[Path, str]] = []
    for suffix in ARTIFACT_SUFFIXES[platform]:
        matches = sorted(
            entry for entry in entries if entry.is_file() and entry.name.endswith(suffix)
        )
        if len(matches) != 1:
            names = ", ".join(sorted(entry.name for entry in entries)) or "(empty)"
            raise BuildError(
                f"Expected exactly one *{suffix} artifact from Dioxus, found {len(matches)}.\n"
                f"Files in the bundle output: {names}"
            )
        artifacts.append((matches[0], suffix))
    return artifacts


def build(args: argparse.Namespace) -> int:
    cargo = shutil.which("cargo")
    if cargo is None:
        raise BuildError("cargo was not found on PATH. Install a Rust toolchain first.")

    host_target = rust_host_target()
    target = args.target or host_target
    platform = platform_from_target(target)
    arch = arch_from_target(target)

    host_platform = platform_from_target(host_target)
    if platform != host_platform:
        raise BuildError(
            f"Cannot build a {platform} bundle from a {host_platform} host. "
            "Dioxus desktop bundles must be built on their target operating system."
        )

    version = package_version(cargo)
    dx = find_dioxus_cli(args.dx)
    dx_version = check_dioxus_cli(dx)

    out_dir = Path(args.out_dir).expanduser() if args.out_dir else REPO_ROOT / "dist"
    out_dir = out_dir.resolve()

    command = [
        str(dx),
        "bundle",
        "--release",
        "--desktop",
        "--package",
        PACKAGE_NAME,
        "--locked",
        "--out-dir",
        "",
    ]
    for package_type in PACKAGE_TYPES[platform]:
        command.extend(["--package-types", package_type])
    if args.target:
        command.extend(["--target", args.target])

    env = os.environ.copy()
    env.setdefault("DX_TELEMETRY_ENABLED", "false")

    log(f"Building {PRODUCT_NAME} {version} for {target} with Dioxus CLI {dx_version}")
    with tempfile.TemporaryDirectory(prefix="markbay-bundle-") as temporary:
        stage = Path(temporary)
        command[command.index("--out-dir") + 1] = str(stage)

        if args.dry_run:
            print(" ".join(command))
            return 0

        result = run_checked(command, env=env)
        if result.returncode != 0:
            raise BuildError(f"Dioxus CLI failed with exit code {result.returncode}.")

        artifacts = collect_artifacts(stage, platform)
        out_dir.mkdir(parents=True, exist_ok=True)
        written: list[Path] = []

        for source, suffix in artifacts:
            destination = out_dir / final_artifact_name(version, platform, arch, suffix)
            temporary_destination = out_dir / f".{destination.name}.{os.getpid()}.tmp"
            try:
                shutil.copy2(source, temporary_destination)
                os.replace(temporary_destination, destination)
            finally:
                temporary_destination.unlink(missing_ok=True)
            written.append(destination)

        written.sort(key=lambda path: path.name)
        checksum_path = out_dir / f"SHA256SUMS-{platform}-{arch}.txt"
        checksum_tmp = out_dir / f".{checksum_path.name}.{os.getpid()}.tmp"
        try:
            with checksum_tmp.open("w", encoding="utf-8", newline="\n") as handle:
                for path in written:
                    handle.write(f"{sha256_file(path)}  {path.name}\n")
            os.replace(checksum_tmp, checksum_path)
        finally:
            checksum_tmp.unlink(missing_ok=True)

    log(f"Artifacts written to {out_dir}:")
    for path in [*written, checksum_path]:
        print(f"  {path}")
    return 0


def parse_args(argv: list[str] | None = None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description=(
            "Build MarkBay's native release bundles for the current platform. "
            "Run once per target OS (macOS, Windows, Linux) to collect every installer."
        )
    )
    parser.add_argument(
        "--out-dir",
        metavar="DIR",
        help="Directory for the finished installers (default: <repo>/dist).",
    )
    parser.add_argument(
        "--target",
        metavar="TRIPLE",
        help=(
            "Rust target triple for the current OS (for example x86_64-apple-darwin "
            "on an Apple Silicon Mac). The target OS must match the host OS."
        ),
    )
    parser.add_argument(
        "--dx",
        metavar="PATH",
        help="Path to the Dioxus CLI executable. Defaults to dx on PATH.",
    )
    parser.add_argument(
        "--dry-run",
        action="store_true",
        help="Check metadata and tool versions, print the dx command, and exit.",
    )
    return parser.parse_args(argv)


def main(argv: list[str] | None = None) -> int:
    args = parse_args(argv)
    try:
        return build(args)
    except BuildError as error:
        print(f"error: {error}", file=sys.stderr)
        return 1
    except KeyboardInterrupt:
        print("error: build interrupted", file=sys.stderr)
        return 130


if __name__ == "__main__":
    raise SystemExit(main())
