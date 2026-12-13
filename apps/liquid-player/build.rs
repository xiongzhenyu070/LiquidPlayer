fn main() {
    println!("cargo:rerun-if-changed=resources/app.rc");
    println!("cargo:rerun-if-changed=../../assets/liquid-player.ico");

    #[cfg(target_os = "windows")]
    compile_win_icon();
}

#[cfg(target_os = "windows")]
fn compile_win_icon() {
    use std::path::PathBuf;
    use std::process::Command;

    let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    let res_obj = out_dir.join("app_icon.lib");

    let windres_candidates = ["windres.exe", r"D:\mingw64\bin\windres.exe"];
    for bin in windres_candidates {
        let status = Command::new(bin)
            .args([
                "-i",
                "resources/app.rc",
                "--target=pe-x86-64",
                "-O",
                "coff",
                "-o",
            ])
            .arg(&res_obj)
            .status();
        if let Ok(st) = status {
            if st.success() && res_obj.exists() {
                println!("cargo:rustc-link-arg={}", res_obj.display());
                return;
            }
        }
    }
    println!("cargo:warning=windres.exe not found; executable built without embedded icon");
}
