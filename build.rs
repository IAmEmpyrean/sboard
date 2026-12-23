use std::{
    env,
    path::{Path, PathBuf},
    process::Command,
};
fn main() {
    println!("cargo:rerun-if-changed=assets/sboard.ico");
    println!("cargo:rerun-if-changed=assets/sboard.rc");
    println!("cargo:rerun-if-env-changed=SBOARD_WINDRES");
    println!("cargo:rerun-if-env-changed=SBOARD_RC");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if target_env == "msvc" {
        let path = env::var_os("SBOARD_RC")
            .map(PathBuf::from)
            .or_else(find_sdk_rc)
            .unwrap_or_else(|| PathBuf::from("rc.exe"));
        let res = out.join("sboard.res");
        let status = Command::new(path)
            .args(["/nologo", "/fo"])
            .arg(&res)
            .arg("assets/sboard.rc")
            .status()
            .expect("Windows SDK resource compiler rc.exe (set SBOARD_RC if needed)");
        assert!(status.success(), "Windows icon resource compilation failed");
        println!("cargo:rustc-link-arg-bin=sboard={}", res.display());
    } else {
        let target = env::var("TARGET").unwrap();
        let linker_key = format!(
            "CARGO_TARGET_{}_LINKER",
            target.replace('-', "_").to_uppercase()
        );
        let windres = env::var_os("SBOARD_WINDRES")
            .map(PathBuf::from)
            .or_else(|| {
                env::var_os(linker_key).and_then(|p| {
                    Path::new(&p)
                        .parent()
                        .map(|p| p.join("x86_64-w64-mingw32-windres"))
                })
            })
            .unwrap_or_else(|| PathBuf::from("x86_64-w64-mingw32-windres"));
        let obj = out.join("sboard-icon.o");
        let status = Command::new(windres)
            .env("TMPDIR", &out)
            .args([
                "-i",
                "assets/sboard.rc",
                "-O",
                "coff",
                "-F",
                "pe-x86-64",
                "-o",
            ])
            .arg(&obj)
            .status()
            .expect("Windows resource compiler windres (set SBOARD_WINDRES)");
        assert!(status.success(), "Windows icon resource compilation failed");
        println!("cargo:rustc-link-arg-bin=sboard={}", obj.display());
    }
}
fn find_sdk_rc() -> Option<PathBuf> {
    let base = PathBuf::from(env::var_os("ProgramFiles(x86)")?)
        .join("Windows Kits")
        .join("10")
        .join("bin");
    let mut paths: Vec<_> = std::fs::read_dir(base)
        .ok()?
        .flatten()
        .map(|d| d.path().join("x64").join("rc.exe"))
        .filter(|p| p.is_file())
        .collect();
    paths.sort();
    paths.pop()
}
