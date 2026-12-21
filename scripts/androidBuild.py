#!/usr/bin/env python3
import hashlib
import os
import re
import shutil
import subprocess
from pathlib import Path

androidTarget = "aarch64-linux-android"
androidAbi = "arm64-v8a"
androidApi = "24"
androidPackage = "de.shareui.renet"
androidActivity = "de.shareui.renet/.ClientActivity"


def copyTreeFiltered(src, dst, ignoreNames=()):
    if dst.exists():
        shutil.rmtree(dst)
    ignoreSet = set(ignoreNames)

    def ignoreCb(_dirPath, names):
        return [n for n in names if n in ignoreSet]

    shutil.copytree(src, dst, ignore=ignoreCb)


def sha256File(path):
    digest = hashlib.sha256()
    with open(path, "rb") as handle:
        while chunk := handle.read(65536):
            digest.update(chunk)
    return digest.hexdigest()


def stageAssets(rootDir, resDir, assetsRoot):
    integrityDir = assetsRoot / "asset_integrity_files"
    dataDst = integrityDir / "data"
    copyTreeFiltered(resDir / "data", dataDst, ignoreNames=("languages",))

    langSrc = rootDir / "data/languages"
    if langSrc.is_dir():
        copyTreeFiltered(langSrc, dataDst / "languages")

    relPaths = []
    for walkRoot, _, files in os.walk(dataDst):
        for fileName in files:
            relPaths.append(Path(walkRoot, fileName).relative_to(integrityDir).as_posix())
    relPaths.sort()

    indexLines = [f"{rel} {sha256File(integrityDir / rel)}" for rel in relPaths]
    indexBody = "\n".join(indexLines) + "\n"
    aggHash = hashlib.sha256(indexBody.encode("utf-8")).hexdigest()
    (integrityDir / "integrity.txt").write_text(f"{aggHash}\n{indexBody}", encoding="utf-8")


def findAndroidSdk(env):
    for key in ("ANDROID_HOME", "ANDROID_SDK_ROOT"):
        val = env.get(key, "").strip()
        if val and Path(val).is_dir():
            return Path(val)
    homeSdk = Path.home() / "Android/Sdk"
    if homeSdk.is_dir():
        return homeSdk
    raise RuntimeError("Android SDK not found; set ANDROID_HOME or ANDROID_SDK_ROOT")


def findAndroidNdk(env, sdkPath):
    for key in ("ANDROID_NDK_HOME", "ANDROID_NDK_ROOT", "NDK_HOME"):
        val = env.get(key, "").strip()
        if val and Path(val).is_dir():
            return Path(val)
    ndkParent = sdkPath / "ndk"
    if ndkParent.is_dir():
        versions = sorted([p for p in ndkParent.iterdir() if p.is_dir()])
        if versions:
            return versions[-1]
    raise RuntimeError("Android NDK not found; set ANDROID_NDK_HOME")


def findJavaHome(env):
    current = env.get("JAVA_HOME", "").strip()
    if current and Path(current).is_dir():
        return Path(current)
    for candidate in (
        "/usr/lib/jvm/java-21-openjdk",
        "/usr/lib/jvm/java-17-openjdk",
        "/usr/lib/jvm/default",
    ):
        p = Path(candidate)
        if p.is_dir():
            return p
    return None


def resolveAndroidEnv(baseEnv):
    env = baseEnv.copy()
    sdkPath = findAndroidSdk(env)
    ndkPath = findAndroidNdk(env, sdkPath)
    env["ANDROID_HOME"] = str(sdkPath)
    env["ANDROID_SDK_ROOT"] = str(sdkPath)
    env["ANDROID_NDK_HOME"] = str(ndkPath)
    env["ANDROID_NDK_ROOT"] = str(ndkPath)
    env["CARGO_NDK_API"] = androidApi

    javaHome = findJavaHome(env)
    if javaHome is not None:
        env["JAVA_HOME"] = str(javaHome)

    cargoBin = str(Path.home() / ".cargo/bin")
    platformTools = str(sdkPath / "platform-tools")
    pathParts = env.get("PATH", "").split(os.pathsep) if env.get("PATH") else []
    for extra in (cargoBin, platformTools):
        if extra not in pathParts and Path(extra).is_dir():
            pathParts.insert(0, extra)
    env["PATH"] = os.pathsep.join(pathParts)
    return env


def readVersionInfo(rootDir):
    cargoText = (rootDir / "Cargo.toml").read_text(encoding="utf-8")
    inPkg = False
    versionName = "20.4.0"
    for line in cargoText.splitlines():
        s = line.strip()
        if s.startswith("["):
            inPkg = s == "[workspace.package]"
            continue
        if inPkg:
            match = re.match(r'^version\s*=\s*"([^"]+)"', s)
            if match:
                versionName = match.group(1)
                break
    parts = [int(p) for p in re.findall(r"\d+", versionName)[:3]]
    while len(parts) < 3:
        parts.append(0)
    versionCode = parts[0] * 1000 + parts[1] * 10 + parts[2]
    return versionName, versionCode


def findApk(apkDir):
    apks = sorted(apkDir.glob("*.apk"))
    if not apks:
        raise RuntimeError(f"No APK produced in {apkDir}")
    for apk in apks:
        if not apk.name.endswith("-unsigned.apk"):
            return apk
    return apks[0]


def buildAndroid(rootDir, baseEnv, isRelease, cargoArgs, includeServer=True, versionName=None):
    env = resolveAndroidEnv(baseEnv)
    resDir = rootDir / "build/ddnet-resources"
    if not (resDir / "CMakeLists.txt").exists():
        subprocess.run(
            ["cargo", "build", "-p", "renet-ddnet-resources"],
            cwd=rootDir,
            env=env,
            check=True,
        )

    profileDirName = "release" if isRelease else "debug"
    clientCmd = [
        "cargo",
        "ndk",
        "-t",
        androidAbi,
        "-P",
        androidApi,
        "build",
        "-p",
        "renet-gameclient",
        "--lib",
    ]
    if isRelease:
        clientCmd.append("--release")
    clientCmd.extend(cargoArgs)
    print("run:", " ".join(clientCmd))
    subprocess.run(clientCmd, cwd=rootDir, env=env, check=True)

    if includeServer:
        serverCmd = [
            "cargo",
            "ndk",
            "-t",
            androidAbi,
            "-P",
            androidApi,
            "build",
            "-p",
            "renet-server",
        ]
        if isRelease:
            serverCmd.append("--release")
        serverCmd.extend(cargoArgs)
        print("run:", " ".join(serverCmd))
        subprocess.run(serverCmd, cwd=rootDir, env=env, check=True)

    targetRoot = Path(env.get("CARGO_TARGET_DIR", rootDir / "target"))
    outLibDir = targetRoot / androidTarget / profileDirName
    stageDir = rootDir / "build/android/stage"
    jniAbiDir = stageDir / "jniLibs" / androidAbi
    jniAbiDir.mkdir(parents=True, exist_ok=True)

    clientSo = outLibDir / "librenet_gameclient.so"
    if not clientSo.is_file():
        raise RuntimeError(f"Expected client cdylib missing at {clientSo}")
    shutil.copy2(clientSo, jniAbiDir / "librenet.so")

    serverDst = jniAbiDir / "libDDNet-Server.so"
    if includeServer:
        serverSo = outLibDir / "renet-server/libDDNet-Server.so"
        if not serverSo.is_file():
            raise RuntimeError(f"Expected server shared library missing at {serverSo}")
        shutil.copy2(serverSo, serverDst)
    elif serverDst.exists():
        serverDst.unlink()

    stageAssets(rootDir, resDir, stageDir / "assets")

    verName, verCode = readVersionInfo(rootDir)
    if versionName:
        verName = versionName

    androidDir = rootDir / "android"
    gradlew = androidDir / ("gradlew.bat" if os.name == "nt" else "gradlew")
    gradleTask = "assembleRelease" if isRelease else "assembleDebug"
    gradleCmd = [
        str(gradlew),
        "--no-daemon",
        gradleTask,
        f"-PrenetStageDir={stageDir}",
        f"-PrenetVersionCode={verCode}",
        f"-PrenetVersionName={verName}",
    ]
    for envKey, propKey in (
        ("RENET_ANDROID_KEYSTORE", "renetKeystore"),
        ("RENET_ANDROID_KEYSTORE_PW", "renetKeystorePw"),
        ("RENET_ANDROID_KEY_ALIAS", "renetKeyAlias"),
    ):
        val = env.get(envKey, "").strip()
        if val:
            gradleCmd.append(f"-P{propKey}={val}")

    print("run:", " ".join(gradleCmd))
    subprocess.run(gradleCmd, cwd=androidDir, env=env, check=True)

    variantDir = androidDir / "build/outputs/apk" / ("release" if isRelease else "debug")
    return findApk(variantDir)


def adbInstallAndRun(baseEnv, apkPath, doInstall, doRun):
    env = resolveAndroidEnv(baseEnv)
    adb = shutil.which("adb", path=env.get("PATH"))
    if not adb:
        raise RuntimeError("adb not found; install Android platform-tools")
    if doInstall:
        cmd = [adb, "install", "-r", str(apkPath)]
        print("run:", " ".join(cmd))
        subprocess.run(cmd, env=env, check=True)
    if doRun:
        cmd = [adb, "shell", "am", "start", "-n", androidActivity]
        print("run:", " ".join(cmd))
        subprocess.run(cmd, env=env, check=True)
