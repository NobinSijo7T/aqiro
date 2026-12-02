use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=../../assets/logo/logo.ico");
    println!("cargo:rerun-if-changed=aqiro.exe.manifest");

    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os != "windows" {
        return;
    }

    let manifest_dir =
        PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let ico_path = manifest_dir.join("../../assets/logo/logo.ico");
    let ico_canon = ico_path
        .canonicalize()
        .expect("assets/logo/logo.ico must exist for Windows builds");
    let app_manifest_path = manifest_dir
        .join("aqiro.exe.manifest")
        .canonicalize()
        .expect("crates/app/aqiro.exe.manifest must exist for Windows builds");

    let major: u16 = std::env::var("CARGO_PKG_VERSION_MAJOR")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let minor: u16 = std::env::var("CARGO_PKG_VERSION_MINOR")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(1);
    let patch: u16 = std::env::var("CARGO_PKG_VERSION_PATCH")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let pkg_version = std::env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.1.0".to_string());

    let ico_clean = normalize_rc_path(&ico_canon);
    let manifest_clean = normalize_rc_path(&app_manifest_path);

    let rc_content = format!(
        r#"1 ICON "{ico_clean}"
1 24 "{manifest_clean}"

1 VERSIONINFO
FILEVERSION {major},{minor},{patch},0
PRODUCTVERSION {major},{minor},{patch},0
FILEFLAGSMASK 0x3fL
FILEFLAGS 0x0L
FILEOS 0x40004L
FILETYPE 0x1L
FILESUBTYPE 0x0L
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "040904B0"
        BEGIN
            VALUE "CompanyName", "AQIRO\0"
            VALUE "FileDescription", "AQIRO - Universal Desktop Search Launcher\0"
            VALUE "FileVersion", "{pkg_version}\0"
            VALUE "InternalName", "AQIRO\0"
            VALUE "LegalCopyright", "Licensed under MIT OR Apache-2.0\0"
            VALUE "OriginalFilename", "AQIRO.exe\0"
            VALUE "ProductName", "AQIRO\0"
            VALUE "ProductVersion", "{pkg_version}\0"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x0409, 1200
    END
END
"#
    );

    let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    let rc_path = out_dir.join("aqiro.rc");
    std::fs::write(&rc_path, rc_content).expect("write aqiro.rc");

    let target_env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if target_env == "gnu" {
        let res_path = out_dir.join("aqiro_res.o");
        let windres =
            std::env::var("WINDRES").unwrap_or_else(|_| "x86_64-w64-mingw32-windres".to_string());
        let status = Command::new(&windres)
            .args([
                rc_path.to_string_lossy().as_ref(),
                "-O",
                "coff",
                "-o",
                res_path.to_string_lossy().as_ref(),
            ])
            .status()
            .unwrap_or_else(|err| panic!("failed to run {windres}: {err}"));
        assert!(status.success(), "{windres} exited with status {status}");
        println!("cargo:rustc-link-arg={}", res_path.display());
    } else if target_env == "msvc" {
        let msvc_res = out_dir.join("aqiro.res");
        let rc_bin = find_msvc_rc().expect(
            "rc.exe not found in PATH or Windows Kits 10 SDK; install Windows SDK or run vcvars64/msvc-dev-cmd",
        );
        let status = Command::new(&rc_bin)
            .args([
                "/nologo",
                "/fo",
                msvc_res.to_string_lossy().as_ref(),
                rc_path.to_string_lossy().as_ref(),
            ])
            .status()
            .unwrap_or_else(|err| panic!("failed to run {}: {err}", rc_bin.display()));
        assert!(
            status.success(),
            "rc.exe ({}) exited with status {status}",
            rc_bin.display()
        );
        println!("cargo:rustc-link-arg={}", msvc_res.display());
    }
}

fn normalize_rc_path(path: &Path) -> String {
    let forward = path.to_string_lossy().replace('\\', "/");
    // Strip Windows UNC prefix \\?\ if canonicalize added it
    forward.strip_prefix("//?/").unwrap_or(&forward).to_string()
}

fn find_msvc_rc() -> Option<PathBuf> {
    if let Some(rc) = std::env::var_os("RC") {
        let p = PathBuf::from(rc);
        if p.is_file() {
            return Some(p);
        }
    }
    if Command::new("rc.exe").arg("/?").output().is_ok() {
        return Some(PathBuf::from("rc.exe"));
    }

    let mut candidates = Vec::new();
    for base in [
        r"C:\Program Files (x86)\Windows Kits\10\bin",
        r"C:\Program Files\Windows Kits\10\bin",
    ] {
        let base_path = Path::new(base);
        if !base_path.is_dir() {
            continue;
        }
        let direct = base_path.join("x64").join("rc.exe");
        if direct.is_file() {
            candidates.push(direct);
        }
        if let Ok(entries) = std::fs::read_dir(base_path) {
            for entry in entries.flatten() {
                let rc = entry.path().join("x64").join("rc.exe");
                if rc.is_file() {
                    candidates.push(rc);
                }
            }
        }
    }
    candidates.sort();
    candidates.pop()
}
