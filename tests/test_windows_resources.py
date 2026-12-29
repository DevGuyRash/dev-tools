"""Exercise both Cargo build entry points without a Windows linker or host install."""

import os
from pathlib import Path
import subprocess

import pytest


@pytest.mark.parametrize("package", ["update-all", "sync-configs"])
def test_windows_build_resources_and_checked_version(tmp_path, package):
    source = Path(__file__).resolve().parents[1] / "crates" / package / "build.rs"
    binary = tmp_path / "build.exe"
    subprocess.run(
        ["rustc", "--edition=2021", source, "-o", binary], cwd=tmp_path, check=True
    )
    env = {
        "TARGET": "x86_64-pc-windows-msvc",
        "CARGO_MANIFEST_DIR": str(tmp_path),
        "CARGO_PKG_NAME": package,
        "CARGO_PKG_VERSION": "1.2.3",
        "CARGO_PKG_VERSION_MAJOR": "1",
        "CARGO_PKG_VERSION_MINOR": "2",
        "CARGO_PKG_VERSION_PATCH": "3",
        "OUT_DIR": str(tmp_path),
    }
    if os.name == "nt":
        env["SystemRoot"] = os.environ["SystemRoot"]
    output = subprocess.run(
        [binary], cwd=tmp_path, env=env, capture_output=True, check=True
    )
    assert b"cargo:rustc-link-arg-bins=/MANIFEST:NO" in output.stdout
    resource = tmp_path / "windows.res"
    image = resource.read_bytes()
    assert f'name="{package}" version="1.2.3.0"'.encode() in image
    assert b'level="asInvoker" uiAccess="false"' in image
    assert f"{package}.exe\0".encode("utf-16le") in image
    # VS_FIXEDFILEINFO signature, structure version and the packed 1.2.3.0 words.
    assert bytes.fromhex("bd04effe 00000100 02000100 00000300") in image

    env["CARGO_PKG_VERSION_PATCH"] = "65536"
    rejected = subprocess.run([binary], cwd=tmp_path, env=env, capture_output=True)
    assert rejected.returncode != 0
    assert b"CARGO_PKG_VERSION_PATCH" in rejected.stderr
    assert b"panicked" not in rejected.stderr
    assert resource.read_bytes() == image
