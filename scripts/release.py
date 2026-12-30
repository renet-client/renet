#!/usr/bin/env python3
import os
import platform
import re
import shlex
import shutil
import subprocess
import sys
import tempfile
import zipfile
from pathlib import Path

from androidBuild import buildAndroid

rootDir = Path(__file__).resolve().parent.parent

targets = [
    ("x86_64-unknown-linux-gnu", "linux"),
    ("aarch64-unknown-linux-gnu", "linux"),
    ("x86_64-pc-windows-gnu", "windows"),
    ("aarch64-apple-darwin", "macos"),
    ("x86_64-apple-darwin", "macos"),
    ("aarch64-linux-android", "android"),
]


def detectHostTarget():
    sysName = platform.system().lower()
    machine = platform.machine().lower()
    arch = "aarch64" if machine in ("arm64", "aarch64") else (
        "x86_64" if machine in ("x86_64", "amd64") else machine
    )
    if sysName == "darwin":
        return f"{arch}-apple-darwin"
    if sysName == "windows":
        return f"{arch}-pc-windows-gnu"
    return f"{arch}-unknown-linux-gnu"


def readWorkspaceVersion():
    cargoText = (rootDir / "Cargo.toml").read_text(encoding="utf-8")
    inPkg = False
    for line in cargoText.splitlines():
        s = line.strip()
        if s.startswith("["):
            inPkg = s == "[workspace.package]"
            continue
        if inPkg:
            m = re.match(r'^version\s*=\s*"([^"]+)"', s)
            if m:
                return m.group(1)
    raise RuntimeError("workspace version not found in Cargo.toml")


def promptValue(label, defaultVal):
    shown = defaultVal if defaultVal else "<empty>"
    ans = input(f"  {label} [{shown}]: ").strip()
    if not ans:
        return defaultVal
    if ans == "-":
        return ""
    return ans


def selectTargets(hostTarget):
    print("Select target platforms (comma-separated numbers, Enter for host):")
    for idx, (triple, osName) in enumerate(targets, start=1):
        tag = " (host)" if triple == hostTarget else ""
        print(f"  {idx}. {osName} ({triple}){tag}")

    raw = input("Targets [host]: ").strip()
    if not raw:
        for t in targets:
            if t[0] == hostTarget:
                return [t]
        raise RuntimeError(f"Host target '{hostTarget}' is not in supported release targets")

    chosen = []
    seen = set()
    for part in raw.split(","):
        part = part.strip()
        if not part:
            continue
        if not part.isdigit():
            raise RuntimeError(f"Invalid target index: '{part}'")
        idx = int(part)
        if idx < 1 or idx > len(targets):
            raise RuntimeError(f"Target index out of range: {idx}")
        pair = targets[idx - 1]
        if pair[0] not in seen:
            chosen.append(pair)
            seen.add(pair[0])
    if not chosen:
        raise RuntimeError("No targets selected")
    return chosen


def readPosixKey():
    import select
    import termios
    import tty

    fd = sys.stdin.fileno()
    oldAttrs = termios.tcgetattr(fd)
    try:
        tty.setcbreak(fd)
        ch = os.read(fd, 1)
        if ch == b"\x1b":
            ready, _, _ = select.select([fd], [], [], 0.05)
            if ready:
                seq = os.read(fd, 2)
                if seq in (b"[A", b"OA"):
                    return "up"
                if seq in (b"[B", b"OB"):
                    return "down"
                # consume remaining bytes of multi-byte CSI keys (e.g. PgUp/Del)
                while seq.startswith(b"[") and len(seq) == 2 and not (65 <= seq[1] <= 90 or 97 <= seq[1] <= 122):
                    r, _, _ = select.select([fd], [], [], 0.01)
                    if not r:
                        break
                    tail = os.read(fd, 1)
                    if not tail or (64 <= tail[0] <= 126):
                        break
            return "esc"
        if ch in (b"\r", b"\n"):
            return "enter"
        if ch == b" ":
            return "space"
        if ch in (b"k", b"K"):
            return "up"
        if ch in (b"j", b"J"):
            return "down"
        if ch in (b"q", b"Q"):
            return "quit"
        return ""
    finally:
        termios.tcsetattr(fd, termios.TCSADRAIN, oldAttrs)


def readWinKey():
    import msvcrt

    ch = msvcrt.getwch()
    if ch in ("\x00", "\xe0"):
        code = msvcrt.getwch()
        if code == "H":
            return "up"
        if code == "P":
            return "down"
        return ""
    if ch in ("\r", "\n"):
        return "enter"
    if ch == " ":
        return "space"
    if ch in ("k", "K"):
        return "up"
    if ch in ("j", "J"):
        return "down"
    if ch in ("q", "Q", "\x1b"):
        return "quit"
    return ""


def readMenuKey():
    if os.name == "nt":
        return readWinKey()
    return readPosixKey()


def formatFlagValue(item):
    if item["kind"] == "bool":
        return "Yes" if item["value"] else "No"
    if item["kind"] == "toggle01":
        return f"{item['value']} ({'on' if item['value'] == '1' else 'off'})"
    return item["value"] if item["value"] else "<empty>"


def renderFlagsMenu(items, selectedIdx, prevLines):
    if prevLines > 0:
        sys.stdout.write(f"\x1b[{prevLines}A\r\x1b[J")
    lines = ["Release flags (Up/Down: move, Enter/Space: edit/toggle, q: cancel):"]
    for i, item in enumerate(items):
        marker = ">" if i == selectedIdx else " "
        valText = formatFlagValue(item)
        lines.append(f" {marker} {item['label']:<28} {valText}")
    startMarker = ">" if selectedIdx == len(items) else " "
    lines.append(f" {startMarker} [ Start build ]")
    sys.stdout.write("\n".join(lines) + "\n")
    sys.stdout.flush()
    return len(lines)


def editFlagItem(item):
    if item["kind"] == "bool":
        item["value"] = not item["value"]
        return
    if item["kind"] == "toggle01":
        item["value"] = "0" if item["value"] == "1" else "1"
        return
    print("  ('-' clears value, Enter keeps current):")
    item["value"] = promptValue(item["label"], item["value"])


def configureFlagsTty(items):
    prevLines = 0
    selectedIdx = 0
    totalRows = len(items) + 1
    while True:
        prevLines = renderFlagsMenu(items, selectedIdx, prevLines)
        key = readMenuKey()
        if key == "up":
            selectedIdx = (selectedIdx - 1) % totalRows
        elif key == "down":
            selectedIdx = (selectedIdx + 1) % totalRows
        elif key in ("enter", "space"):
            if selectedIdx == len(items):
                return
            editFlagItem(items[selectedIdx])
            prevLines = 0
        elif key in ("quit", "esc"):
            raise KeyboardInterrupt


def configureFlagsSequential(items):
    print("Enter values (press Enter to keep default, '-' to clear):")
    for item in items:
        if item["kind"] == "bool":
            ans = input(f"  {item['label']}? [Y/n]: ").strip().lower()
            item["value"] = ans not in ("n", "no")
        else:
            item["value"] = promptValue(item["label"], item["value"])


def configureBuildEnv():
    items = [
        {"key": "RENET_VIDEO_REQUIRE_LIBS", "label": "RENET_VIDEO_REQUIRE_LIBS", "kind": "toggle01", "value": os.environ.get("RENET_VIDEO_REQUIRE_LIBS", "1")},
        {"key": "RENET_SOUND_REQUIRE_LIBS", "label": "RENET_SOUND_REQUIRE_LIBS", "kind": "toggle01", "value": os.environ.get("RENET_SOUND_REQUIRE_LIBS", "1")},
        {"key": "RENET_SOUND_NO_SDL", "label": "RENET_SOUND_NO_SDL", "kind": "toggle01", "value": os.environ.get("RENET_SOUND_NO_SDL", "0")},
        {"key": "RENET_PREFER_BUNDLED_LIBS", "label": "RENET_PREFER_BUNDLED_LIBS", "kind": "toggle01", "value": os.environ.get("RENET_PREFER_BUNDLED_LIBS", "1")},
        {"key": "RENET_SDL2_LIB", "label": "RENET_SDL2_LIB", "kind": "text", "value": os.environ.get("RENET_SDL2_LIB", "")},
        {"key": "RENET_DATA_DIR", "label": "RENET_DATA_DIR", "kind": "text", "value": os.environ.get("RENET_DATA_DIR", "")},
        {"key": "RENET_BINARY_DIR", "label": "RENET_BINARY_DIR", "kind": "text", "value": os.environ.get("RENET_BINARY_DIR", "")},
        {"key": "RUSTFLAGS", "label": "RUSTFLAGS", "kind": "text", "value": os.environ.get("RUSTFLAGS", "")},
        {"key": None, "label": "Extra cargo flags", "kind": "cargo", "value": ""},
        {"key": None, "label": "Include DDNet-Server", "kind": "bool", "value": True},
    ]

    mode = input("Use default release flags/env? [Y/n]: ").strip().lower()
    if mode in ("n", "no"):
        if sys.stdin.isatty() and sys.stdout.isatty():
            configureFlagsTty(items)
        else:
            configureFlagsSequential(items)

    env = os.environ.copy()
    cargoFlags = ""
    includeServer = True
    for item in items:
        if item["kind"] == "cargo":
            cargoFlags = item["value"]
        elif item["kind"] == "bool":
            includeServer = item["value"]
        elif item["value"]:
            env[item["key"]] = item["value"]
        else:
            env.pop(item["key"], None)
    return env, shlex.split(cargoFlags), includeServer


def copyTreeClean(src, dst):
    if dst.exists():
        shutil.rmtree(dst)
    shutil.copytree(src, dst)


def stageWindowsLibs(resDir, stageDir):
    dllDirs = [
        resDir / "ddnet-libs/sdl/windows/lib64",
        resDir / "ddnet-libs/ffmpeg/windows/lib64",
        resDir / "ddnet-libs/opus/windows/lib64",
        resDir / "ddnet-libs/wavpack/windows/lib64",
        resDir / "ddnet-libs/vulkan/windows/lib64",
        resDir / "ddnet-libs/curl/windows/lib64",
        resDir / "ddnet-libs/sqlite3/windows/lib64",
        resDir / "ddnet-libs/ssp/windows/lib64",
    ]
    for d in dllDirs:
        if not d.is_dir():
            continue
        for f in d.iterdir():
            if f.is_file() and f.suffix.lower() == ".dll":
                shutil.copy2(f, stageDir / f.name)


def stageLinuxLibs(resDir, stageDir, triple, env):
    if triple.startswith("x86_64"):
        sdl = resDir / "ddnet-libs/sdl/linux/lib64/libSDL2-2.0.so.0"
        if sdl.is_file():
            shutil.copy2(sdl, stageDir / "libSDL2-2.0.so.0")
        return
    customSdl = env.get("RENET_SDL2_LIB", "").strip()
    if customSdl:
        p = Path(customSdl)
        if p.is_file():
            shutil.copy2(p, stageDir / "libSDL2-2.0.so.0")


def stageMacosLibs(resDir, stageDir, triple, env):
    sub = "libarm64" if triple.startswith("aarch64") else "lib64"
    sdlFw = resDir / f"ddnet-libs/sdl/mac/{sub}/SDL2.framework"
    if sdlFw.is_dir():
        dstFw = stageDir / "SDL2.framework"
        if dstFw.exists():
            shutil.rmtree(dstFw)
        shutil.copytree(sdlFw, dstFw, symlinks=True)

    ffmpegDir = resDir / f"ddnet-libs/ffmpeg/mac/{sub}"
    if ffmpegDir.is_dir():
        for f in ffmpegDir.iterdir():
            if f.is_file() and f.suffix == ".dylib":
                shutil.copy2(f, stageDir / f.name)

    sdkDir = env.get("VULKAN_SDK", "").strip()
    if sdkDir:
        libDir = Path(sdkDir) / "lib"
        if libDir.is_dir():
            for f in libDir.iterdir():
                if (f.name.startswith("libvulkan") or f.name.startswith("libMoltenVK")) and f.suffix == ".dylib":
                    dst = stageDir / f.name
                    if f.is_symlink():
                        os.symlink(os.readlink(f), dst)
                    elif f.is_file():
                        shutil.copy2(f, dst)


def stageClientBinary(binDir, stageDir, osName):
    clientBin = "renet.exe" if osName == "windows" else "renet"
    stagedClientBin = "ReNet.exe" if osName == "windows" else "ReNet"
    shutil.copy2(binDir / clientBin, stageDir / stagedClientBin)
    if osName in ("linux", "macos"):
        linkPath = stageDir / "DDNet"
        if linkPath.exists() or linkPath.is_symlink():
            linkPath.unlink()
        os.symlink(stagedClientBin, linkPath)


def packZipMax(stageDir, outFile):
    if outFile.exists():
        outFile.unlink()
    with zipfile.ZipFile(
        outFile,
        mode="w",
        compression=zipfile.ZIP_DEFLATED,
        compresslevel=9,
    ) as zf:
        for item in sorted(stageDir.rglob("*")):
            if item.is_file():
                zf.write(item, item.relative_to(stageDir))


def packTzstMax(stageDir, outFile):
    if outFile.exists():
        outFile.unlink()
    tmpTar = outFile.with_suffix(".tar")
    if tmpTar.exists():
        tmpTar.unlink()
    subprocess.run(
        ["tar", "-cf", str(tmpTar), "-C", str(stageDir), "."],
        check=True,
    )
    try:
        zstdCmd = ["zstd", "-f", "-T0", "--ultra", "-22", str(tmpTar), "-o", str(outFile)]
        res = subprocess.run(zstdCmd)
        if res.returncode != 0:
            subprocess.run(
                ["zstd", "-f", "-T0", "-19", str(tmpTar), "-o", str(outFile)],
                check=True,
            )
    finally:
        if tmpTar.exists():
            tmpTar.unlink()


def buildTarget(triple, osName, version, env, cargoArgs, includeServer):
    print(f"\n=== Building {triple} ({version}) ===")
    targetEnv = env.copy()
    artifactBase = f"ReNet-{triple}-{version}"
    if osName == "android":
        outDir = rootDir / "build/output"
        outDir.mkdir(parents=True, exist_ok=True)
        # android build does not bundle desktop ffmpeg
        targetEnv.pop("RENET_VIDEO_REQUIRE_LIBS", None)
        apkPath = buildAndroid(
            rootDir,
            targetEnv,
            isRelease=True,
            cargoArgs=cargoArgs,
            includeServer=includeServer,
            versionName=version,
        )
        outApk = outDir / f"{artifactBase}.apk"
        if outApk.exists():
            outApk.unlink()
        shutil.copy2(apkPath, outApk)
        sizeMb = outApk.stat().st_size / (1024 * 1024)
        print(f"Created: {outApk} ({sizeMb:.2f} MiB)")
        return
    if osName == "linux" and triple.startswith("aarch64"):
        # ddnet-libs only ships x86/x86_64 Linux binaries; use system aarch64 libs
        targetEnv["RENET_PREFER_BUNDLED_LIBS"] = "0"
        if triple != detectHostTarget():
            print(
                "note: cross-compiling aarch64-unknown-linux-gnu requires an aarch64 C/C++ toolchain, sysroot, and pkg-config libraries"
            )
    if osName == "macos" and platform.system().lower() != "darwin":
        print(
            "note: cross-compiling macOS from a non-macOS host requires a Darwin SDK/osxcross toolchain"
        )
    if osName == "windows":
        subprocess.run(
            ["cargo", "build", "--release", "-p", "renet-ddnet-resources"],
            cwd=rootDir,
            env=targetEnv,
            check=True,
        )
        zlibInc = rootDir / "build/ddnet-resources/ddnet-libs/zlib/include/webasm"
        if zlibInc.is_dir():
            cflagKey = f"CFLAGS_{triple.replace('-', '_')}"
            prev = targetEnv.get(cflagKey, "")
            targetEnv[cflagKey] = f"{prev} -I{zlibInc}".strip()

    clientCmd = [
        "cargo",
        "build",
        "--release",
        "--target",
        triple,
        "-p",
        "renet-gameclient",
        "--bin",
        "renet",
        *cargoArgs,
    ]
    subprocess.run(clientCmd, cwd=rootDir, env=targetEnv, check=True)

    if includeServer:
        serverCmd = [
            "cargo",
            "build",
            "--release",
            "--target",
            triple,
            "-p",
            "renet-server",
            "--bin",
            "DDNet-Server",
            *cargoArgs,
        ]
        subprocess.run(serverCmd, cwd=rootDir, env=targetEnv, check=True)

    targetRoot = Path(env.get("CARGO_TARGET_DIR", rootDir / "target"))
    binDir = targetRoot / triple / "release"
    resDir = rootDir / "build/ddnet-resources"
    outDir = rootDir / "build/output"
    outDir.mkdir(parents=True, exist_ok=True)

    with tempfile.TemporaryDirectory() as tmp:
        stageDir = Path(tmp) / f"renet-{triple}-{version}"
        stageDir.mkdir(parents=True, exist_ok=True)

        stageClientBinary(binDir, stageDir, osName)

        if includeServer:
            serverBin = "DDNet-Server.exe" if osName == "windows" else "DDNet-Server"
            serverPath = binDir / "renet-server" / serverBin
            if serverPath.is_file():
                shutil.copy2(serverPath, stageDir / serverBin)

        copyTreeClean(resDir / "data", stageDir / "data")
        copyTreeClean(rootDir / "data/languages", stageDir / "data/languages")

        for cfgFile, dstName in [
            (resDir / "storage.cfg", "storage.cfg"),
            (resDir / "license.txt", "license-ddnet.txt"),
            (rootDir / "LICENSE", "LICENSE"),
        ]:
            if cfgFile.is_file():
                shutil.copy2(cfgFile, stageDir / dstName)

        if osName == "windows":
            stageWindowsLibs(resDir, stageDir)
            outArchive = outDir / f"{artifactBase}.zip"
            packZipMax(stageDir, outArchive)
        elif osName == "macos":
            stageMacosLibs(resDir, stageDir, triple, targetEnv)
            outArchive = outDir / f"{artifactBase}.tzst"
            packTzstMax(stageDir, outArchive)
        else:
            stageLinuxLibs(resDir, stageDir, triple, targetEnv)
            outArchive = outDir / f"{artifactBase}.tzst"
            packTzstMax(stageDir, outArchive)

        sizeMb = outArchive.stat().st_size / (1024 * 1024)
        print(f"Created: {outArchive} ({sizeMb:.2f} MiB)")


def main():
    os.chdir(rootDir)
    version = readWorkspaceVersion()
    hostTarget = detectHostTarget()
    chosen = selectTargets(hostTarget)
    env, cargoArgs, includeServer = configureBuildEnv()

    for triple, osName in chosen:
        buildTarget(triple, osName, version, env, cargoArgs, includeServer)


if __name__ == "__main__":
    main()
