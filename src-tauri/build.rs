fn main() {
    #[cfg(target_os = "macos")]
    {
        println!("cargo:rustc-link-lib=framework=LocalAuthentication");
        cc::Build::new()
            .file("src/biometrics_macos.m")
            .flag("-Wno-unused-parameter")
            .compile("teledrive_biometrics_macos");
    }

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-changed=src/mount/cloud_files.cpp");
        cc::Build::new()
            .cpp(true)
            .file("src/mount/cloud_files.cpp")
            .flag_if_supported("/std:c++17")
            .flag_if_supported("/utf-8")
            .compile("telehd_cloud_files");
        println!("cargo:rustc-link-lib=cldapi");
        println!("cargo:rustc-link-lib=shell32");
    }
    tauri_build::build();
}
