#!/usr/bin/env python3
import argparse
import os
import platform
import shlex
import subprocess
import sys
from pathlib import Path

from androidBuild import adbInstallAndRun, buildAndroid

rootDir = Path(__file__).resolve().parent.parent


def hostIsWindows():
    return platform.system().lower() == "windows"


def parseCliArgs(rawArgs):
    parser = argparse.ArgumentParser(add_help=False)
    parser.add_argument("-a", "--android", action="store_true")
    parser.add_argument("-i", "--install", action="store_true")
    parser.add_argument("-r", "--run", action="store_true")
    parser.add_argument("--release", action="store_true")
    parser.add_argument("--no-server", action="store_true")
    parser.add_argument("-h", "--help", action="store_true")
    known, remaining = parser.parse_known_args(rawArgs)
    if known.help:
        print(
            "usage: scripts/dev.py [-a|--android] [-i|--install] [-r|--run] [--release] [--no-server] [cargo args...]"
        )
        sys.exit(0)
    return known, remaining


def main():
    os.chdir(rootDir)
    env = os.environ.copy()
    opts, extraArgs = parseCliArgs(sys.argv[1:])

    profileEnv = env.get("RENET_PROFILE", env.get("PROFILE", "debug")).strip().lower()
    isRelease = profileEnv == "release" or opts.release

    extraFlags = env.get("RENET_CARGO_FLAGS", "").strip()
    if extraFlags:
        extraArgs = shlex.split(extraFlags) + extraArgs

    target = env.get("RENET_TARGET", "").strip()
    useAndroid = opts.android or opts.install or opts.run or ("android" in target)
    if useAndroid:
        apkPath = buildAndroid(
            rootDir,
            env,
            isRelease=isRelease,
            cargoArgs=extraArgs,
            includeServer=not opts.no_server,
        )
        print(f"apk: {apkPath}")
        if opts.install or opts.run:
            adbInstallAndRun(env, apkPath, doInstall=opts.install, doRun=opts.run)
        return

    if target and "windows" in target and not hostIsWindows():
        subprocess.run(
            ["cargo", "build", "-p", "renet-ddnet-resources"],
            cwd=rootDir,
            env=env,
            check=True,
        )
        zlibInc = rootDir / "build/ddnet-resources/ddnet-libs/zlib/include/webasm"
        if zlibInc.is_dir():
            cflagKey = f"CFLAGS_{target.replace('-', '_')}"
            prev = env.get(cflagKey, "")
            env[cflagKey] = f"{prev} -I{zlibInc}".strip()

    cmd = ["cargo", "build", "-p", "renet-gameclient", "--bin", "renet"]
    if isRelease:
        cmd.append("--release")
    if target:
        cmd.extend(["--target", target])
    cmd.extend(extraArgs)

    trackedVars = [
        "RENET_VIDEO_REQUIRE_LIBS",
        "RENET_SOUND_REQUIRE_LIBS",
        "RENET_SOUND_NO_SDL",
        "RENET_PREFER_BUNDLED_LIBS",
        "RENET_SDL2_LIB",
        "RENET_DATA_DIR",
        "RENET_BINARY_DIR",
        "VULKAN_SDK",
        "RUSTFLAGS",
    ]
    activeEnv = [f"{k}={env[k]}" for k in trackedVars if env.get(k)]
    if activeEnv:
        print("env:", " ".join(activeEnv))
    print("run:", " ".join(cmd))

    res = subprocess.run(cmd, env=env)
    if res.returncode != 0:
        sys.exit(res.returncode)

    profileDirName = "release" if isRelease else "debug"
    targetDir = Path(env.get("CARGO_TARGET_DIR", rootDir / "target"))
    binDir = targetDir / target / profileDirName if target else targetDir / profileDirName
    isWinTarget = ("windows" in target) if target else hostIsWindows()
    exeName = "renet.exe" if isWinTarget else "renet"
    binPath = binDir / exeName
    print(f"binary: {binPath}")


if __name__ == "__main__":
    main()
