#!/usr/bin/env python3
"""构建 .deb 包（纯标准库，无需 dpkg-deb / cargo-deb）。

用法：先 cargo build --release，然后
    python3 packaging/build-deb.py [--version X.Y.Z]
产物：dist/filefound_<version>_<arch>.deb
"""
import gzip
import hashlib
import io
import os
import platform
import sys
import tarfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DIST = ROOT / "dist"
BIN = ROOT / "target" / "release" / "filefound"
ASSETS = ROOT / "assets"
TEMPLATE = ROOT / "packaging" / "filefound.desktop.in"


def read_version() -> str:
    for line in (ROOT / "Cargo.toml").read_text(encoding="utf-8").splitlines():
        if line.strip().startswith("version"):
            return line.split('"')[1]
    raise SystemExit("无法从 Cargo.toml 读取 version")


def deb_arch() -> str:
    m = platform.machine().lower()
    return {"x86_64": "amd64", "amd64": "amd64", "aarch64": "arm64", "arm64": "arm64"}.get(
        m, m
    )


def tar_add_file(tf: tarfile.TarFile, name: str, data: bytes, mode: int) -> None:
    ti = tarfile.TarInfo(name)
    ti.size = len(data)
    ti.mode = mode
    ti.uid = 0
    ti.gid = 0
    ti.uname = "root"
    ti.gname = "root"
    ti.mtime = 0
    tf.addfile(ti, io.BytesIO(data))


def tar_add_dir(tf: tarfile.TarFile, name: str, mode: int = 0o755) -> None:
    ti = tarfile.TarInfo(name)
    ti.type = tarfile.DIRTYPE
    ti.mode = mode
    ti.uid = 0
    ti.gid = 0
    ti.uname = "root"
    ti.gname = "root"
    ti.mtime = 0
    tf.addfile(ti)


def build_data_tar() -> tuple[bytes, dict[str, bytes]]:
    """返回 (data.tar.gz 字节, {安装路径: 内容} 用于 md5sums)。"""
    entries: list[tuple[str, bytes, int]] = []
    desktop = TEMPLATE.read_text(encoding="utf-8").replace("@EXEC@", "/usr/bin/filefound")
    entries.append(("usr/bin/filefound", BIN.read_bytes(), 0o755))
    entries.append(("usr/share/applications/filefound.desktop", desktop.encode(), 0o644))
    entries.append(("usr/share/icons/hicolor/scalable/apps/filefound.svg",
                    (ASSETS / "filefound.svg").read_bytes(), 0o644))
    entries.append(("usr/share/icons/hicolor/128x128/apps/filefound.png",
                    (ASSETS / "filefound.png").read_bytes(), 0o644))
    lic = ROOT / "LICENSE"
    if lic.exists():
        entries.append(("usr/share/doc/filefound/copyright", lic.read_bytes(), 0o644))

    dirs = [
        "usr/", "usr/bin/", "usr/share/", "usr/share/applications/",
        "usr/share/icons/", "usr/share/icons/hicolor/",
        "usr/share/icons/hicolor/scalable/", "usr/share/icons/hicolor/scalable/apps/",
        "usr/share/icons/hicolor/128x128/", "usr/share/icons/hicolor/128x128/apps/",
        "usr/share/doc/", "usr/share/doc/filefound/",
    ]

    buf = io.BytesIO()
    with tarfile.open(fileobj=buf, mode="w") as tf:
        for d in dirs:
            tar_add_dir(tf, "./" + d)
        for name, data, mode in entries:
            tar_add_file(tf, "./" + name, data, mode)
    raw = buf.getvalue()
    gz = gzip.compress(raw, mtime=0)
    md5s = {name: data for name, data, _ in entries}
    return gz, md5s


def build_control_tar(version: str, arch: str, md5s: dict[str, bytes]) -> bytes:
    control = (
        "Package: filefound\n"
        f"Version: {version}\n"
        "Section: utils\n"
        "Priority: optional\n"
        f"Architecture: {arch}\n"
        "Maintainer: FileFound <noreply@example.com>\n"
        "Depends: libc6, libgl1, libegl1, libxkbcommon0, libwayland-client0, libx11-6, libxcb1\n"
        "Recommends: wmctrl\n"
        "Description: 轻量本地文件搜索（随用随关）\n"
        " FileFound 建立本地文件名索引，秒开；快捷键唤起，支持\n"
        " ext:/glob 过滤、收藏与最近打开。\n"
    )
    md5_lines = "".join(
        f"{hashlib.md5(data).hexdigest()}  {name}\n" for name, data in sorted(md5s.items())
    )
    buf = io.BytesIO()
    with tarfile.open(fileobj=buf, mode="w") as tf:
        tar_add_file(tf, "./control", control.encode(), 0o644)
        tar_add_file(tf, "./md5sums", md5_lines.encode(), 0o644)
    return gzip.compress(buf.getvalue(), mtime=0), control


def ar_member(name: str, data: bytes) -> bytes:
    """构造一个 ar 成员（GNU/BSD 通用 60 字节头）。"""
    hdr = (
        f"{name:<16}{int(time.time()):<12}{0:<6}{0:<6}{0o100644:<8}{len(data):<10}`\n"
    ).encode()
    assert len(hdr) == 60, len(hdr)
    out = hdr + data
    if len(data) % 2 == 1:
        out += b"\n"
    return out


def main() -> None:
    if not BIN.exists():
        raise SystemExit(f"未找到 {BIN}，请先 cargo build --release")
    version = sys.argv[sys.argv.index("--version") + 1] if "--version" in sys.argv else read_version()
    arch = deb_arch()

    data_gz, md5s = build_data_tar()
    control_gz, _control = build_control_tar(version, arch, md5s)

    deb = bytearray(b"!<arch>\n")
    deb += ar_member("debian-binary", b"2.0\n")
    deb += ar_member("control.tar.gz", control_gz)
    deb += ar_member("data.tar.gz", data_gz)

    DIST.mkdir(parents=True, exist_ok=True)
    out = DIST / f"filefound_{version}_{arch}.deb"
    out.write_bytes(deb)
    print(f"✅ 生成 {out}（{len(deb)} 字节，arch={arch}）")


if __name__ == "__main__":
    main()
