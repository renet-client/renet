use std::env;
use std::fs;
use std::path::{Path, PathBuf};

fn copy_dir_filtered(from: &Path, to: &Path, skip_top_dir: Option<&str>) {
    if !from.exists() {
        return;
    }
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap().flatten() {
        let name = entry.file_name();
        if skip_top_dir.is_some_and(|s| name == s) {
            continue;
        }
        let path = entry.path();
        let dest = to.join(&name);
        if entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
            copy_dir_filtered(&path, &dest, None);
        } else {
            copy_if_changed(&path, &dest);
        }
    }
}

fn copy_if_changed(from: &Path, to: &Path) {
    let fresh = to
        .metadata()
        .and_then(|d| Ok((d.len(), d.modified()?)))
        .ok()
        == from
            .metadata()
            .and_then(|s| Ok((s.len(), s.modified()?)))
            .ok();
    if !fresh {
        let _ = fs::copy(from, to);
    }
}

fn main() {
    let manifest = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let out_dir = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let root = manifest.parent().unwrap().parent().unwrap();
    let lang_dir = root.join("data/languages");
    let fonts_dir = root.join("data/fonts");
    let audio_dir = root.join("data/audio");

    println!("cargo::rerun-if-env-changed=RENET_PREFER_BUNDLED_LIBS");
    println!("cargo::rerun-if-changed={}", lang_dir.display());
    println!("cargo::rerun-if-changed={}", fonts_dir.display());
    println!("cargo::rerun-if-changed={}", audio_dir.display());

    let mut entries: Vec<(String, PathBuf)> = Vec::new();
    if let Ok(rd) = fs::read_dir(&lang_dir) {
        for entry in rd.flatten() {
            let path = entry.path();
            if path.extension().is_some_and(|e| e == "yaml" || e == "yml")
                && let Some(name) = path.file_name().and_then(|n| n.to_str())
            {
                println!("cargo::rerun-if-changed={}", path.display());
                entries.push((format!("languages/{name}"), path));
            }
        }
    }
    entries.sort_by(|a, b| a.0.cmp(&b.0));

    let mut code =
        String::from("pub fn lookup_language(path: &str) -> Option<&'static [u8]> {\n    match path {\n");
    for (key, path) in &entries {
        let abs = fs::canonicalize(path).unwrap_or_else(|_| path.clone());
        let path_str = abs.to_string_lossy().replace('\\', "\\\\");
        code.push_str(&format!(
            "        \"{key}\" => Some(include_bytes!(\"{path_str}\")),\n"
        ));
    }
    code.push_str("        _ => None,\n    }\n}\n");
    fs::write(out_dir.join("languages_embed.rs"), code).unwrap();

    // Place data/ (plus bundled Windows DLLs or Linux SDL2) next to the binary
    // in target/<profile>/ so dev builds run from any working directory.
    let res_dir = env::var_os("DEP_DDNET_RESOURCES_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join("build/ddnet-resources"));
    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os == "android" {
        let jni_exports = [
            "JNI_OnLoad",
            "Java_org_libsdl_app_SDLActivity_nativeAddTouch",
            "Java_org_libsdl_app_SDLActivity_nativeFocusChanged",
            "Java_org_libsdl_app_SDLActivity_nativeGetHint",
            "Java_org_libsdl_app_SDLActivity_nativeGetHintBoolean",
            "Java_org_libsdl_app_SDLActivity_nativeGetVersion",
            "Java_org_libsdl_app_SDLActivity_nativeLowMemory",
            "Java_org_libsdl_app_SDLActivity_nativePause",
            "Java_org_libsdl_app_SDLActivity_nativePermissionResult",
            "Java_org_libsdl_app_SDLActivity_nativeQuit",
            "Java_org_libsdl_app_SDLActivity_nativeResume",
            "Java_org_libsdl_app_SDLActivity_nativeRunMain",
            "Java_org_libsdl_app_SDLActivity_nativeSendQuit",
            "Java_org_libsdl_app_SDLActivity_nativeSetScreenResolution",
            "Java_org_libsdl_app_SDLActivity_nativeSetenv",
            "Java_org_libsdl_app_SDLActivity_nativeSetupJNI",
            "Java_org_libsdl_app_SDLActivity_onNativeAccel",
            "Java_org_libsdl_app_SDLActivity_onNativeClipboardChanged",
            "Java_org_libsdl_app_SDLActivity_onNativeDropFile",
            "Java_org_libsdl_app_SDLActivity_onNativeKeyDown",
            "Java_org_libsdl_app_SDLActivity_onNativeKeyUp",
            "Java_org_libsdl_app_SDLActivity_onNativeKeyboardFocusLost",
            "Java_org_libsdl_app_SDLActivity_onNativeLocaleChanged",
            "Java_org_libsdl_app_SDLActivity_onNativeMouse",
            "Java_org_libsdl_app_SDLActivity_onNativeOrientationChanged",
            "Java_org_libsdl_app_SDLActivity_onNativeResize",
            "Java_org_libsdl_app_SDLActivity_onNativeSoftReturnKey",
            "Java_org_libsdl_app_SDLActivity_onNativeSurfaceChanged",
            "Java_org_libsdl_app_SDLActivity_onNativeSurfaceCreated",
            "Java_org_libsdl_app_SDLActivity_onNativeSurfaceDestroyed",
            "Java_org_libsdl_app_SDLActivity_onNativeTouch",
            "Java_org_libsdl_app_SDLAudioManager_addAudioDevice",
            "Java_org_libsdl_app_SDLAudioManager_nativeSetupJNI",
            "Java_org_libsdl_app_SDLAudioManager_removeAudioDevice",
            "Java_org_libsdl_app_SDLControllerManager_nativeAddHaptic",
            "Java_org_libsdl_app_SDLControllerManager_nativeAddJoystick",
            "Java_org_libsdl_app_SDLControllerManager_nativeRemoveHaptic",
            "Java_org_libsdl_app_SDLControllerManager_nativeRemoveJoystick",
            "Java_org_libsdl_app_SDLControllerManager_nativeSetupJNI",
            "Java_org_libsdl_app_SDLControllerManager_onNativeHat",
            "Java_org_libsdl_app_SDLControllerManager_onNativeJoy",
            "Java_org_libsdl_app_SDLControllerManager_onNativePadDown",
            "Java_org_libsdl_app_SDLControllerManager_onNativePadUp",
            "Java_org_libsdl_app_SDLInputConnection_nativeCommitText",
            "Java_org_libsdl_app_SDLInputConnection_nativeGenerateScancodeForUnichar",
        ];
        let mut ver = String::from("{\n    global:\n        SDL_main;\n");
        for sym in jni_exports {
            ver.push_str(&format!("        {sym};\n"));
            println!("cargo::rustc-cdylib-link-arg=-Wl,-u,{sym}");
        }
        ver.push_str("};\n");
        let ver_path = out_dir.join("android_sdl_exports.ver");
        fs::write(&ver_path, ver).unwrap();
        println!("cargo::rustc-cdylib-link-arg=-Wl,-soname,librenet.so");
        println!(
            "cargo::rustc-cdylib-link-arg=-Wl,--version-script={}",
            ver_path.display()
        );
        return;
    }
    if let Some(profile_dir) = out_dir.ancestors().nth(3) {
        let target_data = profile_dir.join("data");
        copy_dir_filtered(&res_dir.join("data"), &target_data, Some("languages"));
        copy_dir_filtered(&lang_dir, &target_data.join("languages"), None);
        copy_dir_filtered(&fonts_dir, &target_data.join("fonts"), None);
        copy_dir_filtered(&audio_dir, &target_data.join("audio"), None);
        let target_arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
        let prefer_bundled = env::var("RENET_PREFER_BUNDLED_LIBS").is_ok_and(|v| v == "1");
        if target_os == "linux" && prefer_bundled {
            let sdl_so = res_dir.join("ddnet-libs/sdl/linux/lib64/libSDL2-2.0.so.0");
            if sdl_so.is_file() {
                copy_if_changed(&sdl_so, &profile_dir.join("libSDL2-2.0.so.0"));
            }
        }
        if target_os == "macos" && prefer_bundled {
            let sub = if target_arch == "aarch64" {
                "libarm64"
            } else {
                "lib64"
            };
            let sdl_fw = res_dir.join("ddnet-libs/sdl/mac").join(sub).join("SDL2.framework");
            copy_dir_filtered(&sdl_fw, &profile_dir.join("SDL2.framework"), None);
            let ffmpeg_dir = res_dir.join("ddnet-libs/ffmpeg/mac").join(sub);
            if let Ok(rd) = fs::read_dir(&ffmpeg_dir) {
                for entry in rd.flatten() {
                    let p = entry.path();
                    if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("dylib")) {
                        copy_if_changed(&p, &profile_dir.join(entry.file_name()));
                    }
                }
            }
        }
        if target_os == "windows" {
            let dll_dirs = [
                res_dir.join("ddnet-libs/sdl/windows/lib64"),
                res_dir.join("ddnet-libs/ffmpeg/windows/lib64"),
                res_dir.join("ddnet-libs/opus/windows/lib64"),
                res_dir.join("ddnet-libs/wavpack/windows/lib64"),
                res_dir.join("ddnet-libs/vulkan/windows/lib64"),
            ];
            for dir in &dll_dirs {
                if let Ok(rd) = fs::read_dir(dir) {
                    for entry in rd.flatten() {
                        let p = entry.path();
                        if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("dll")) {
                            copy_if_changed(&p, &profile_dir.join(entry.file_name()));
                        }
                    }
                }
            }
        }
    }
}
