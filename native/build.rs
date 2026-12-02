use std::{env, fs, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rustc-link-arg-bin=PointPC=/DEPENDENTLOADFLAG:2048");
    println!("cargo:rerun-if-changed=pointpc.rc");
    println!("cargo:rerun-if-changed=pointpc.manifest");
    println!("cargo:rerun-if-env-changed=POINTPC_RC");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let rc = env::var_os("POINTPC_RC")
        .map(PathBuf::from)
        .or_else(|| {
            let root = PathBuf::from(env::var_os("ProgramFiles(x86)")?);
            fs::read_dir(root.join("Windows Kits/10/bin"))
                .ok()?
                .filter_map(Result::ok)
                .map(|item| item.path().join("x64/rc.exe"))
                .filter(|path| path.is_file())
                .max()
        })
        .unwrap_or_else(|| PathBuf::from("rc.exe"));
    let out_dir = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR"));
    let major = env!("CARGO_PKG_VERSION_MAJOR");
    let minor = env!("CARGO_PKG_VERSION_MINOR");
    let patch = env!("CARGO_PKG_VERSION_PATCH");
    let version = if patch == "0" {
        format!("{major}.{minor}")
    } else {
        format!("{major}.{minor}.{patch}")
    };
    fs::write(
        out_dir.join("pointpc-version.h"),
        format!(
            "#define POINTPC_VERSION {major},{minor},{patch},0\n\
             #define POINTPC_FILE_VERSION \"{major}.{minor}.{patch}.0\\0\"\n\
             #define POINTPC_PRODUCT_VERSION \"{version}\\0\"\n"
        ),
    )
    .expect("No se pudo generar la versión de PointPC para rc.exe");
    let output = out_dir.join("pointpc.res");
    let status = Command::new(rc)
        .args(["/nologo", "/i"])
        .arg(&out_dir)
        .arg("/fo")
        .arg(&output)
        .arg("pointpc.rc")
        .status()
        .expect("Se requiere rc.exe del SDK de Windows para compilar PointPC");
    assert!(
        status.success(),
        "No se pudieron compilar los metadatos de PointPC"
    );
    println!("cargo:rustc-link-arg-bin=PointPC={}", output.display());
}
