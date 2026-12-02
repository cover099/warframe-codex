fn main() {
    // The console window is a property of the *build profile*, not of debug assertions. A
    // pre-release build leaves assertions on so the `[DEBUG-…]` tracing survives, and gating the
    // Windows subsystem on `debug_assertions` handed every tester an extra black cmd window.
    println!("cargo::rustc-check-cfg=cfg(release_profile)");
    if std::env::var("PROFILE").as_deref() == Ok("release") {
        println!("cargo::rustc-cfg=release_profile");
    }

    // `tauri-build` embeds the Common-Controls v6 manifest into `resource.lib` via
    // `cargo:rustc-link-arg-bins`, which Cargo skips for `lib` unit-test executables
    // (`app_lib-<hash>.exe`). On Windows MSVC, embed the manifest via `cargo::rustc-link-arg`
    // instead so both the main binary and test harnesses link comctl32 v6 and do not fail at
    // process startup with STATUS_ENTRYPOINT_NOT_FOUND (0xc0000139).
    let is_windows_msvc = std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc");

    if is_windows_msvc {
        let out_dir = std::path::PathBuf::from(
            std::env::var_os("OUT_DIR").expect("OUT_DIR must be set for build script"),
        );
        let manifest_path = out_dir.join("windows-app-manifest.xml");
        std::fs::write(
            &manifest_path,
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <dependency>
    <dependentAssembly>
      <assemblyIdentity
        type="win32"
        name="Microsoft.Windows.Common-Controls"
        version="6.0.0.0"
        processorArchitecture="*"
        publicKeyToken="6595b64144ccf1df"
        language="*"
      />
    </dependentAssembly>
  </dependency>
</assembly>
"#,
        )
        .expect("failed to write Windows application manifest");

        let attrs = tauri_build::Attributes::new()
            .windows_attributes(tauri_build::WindowsAttributes::new_without_app_manifest());
        tauri_build::try_build(attrs).expect("failed to run tauri-build");

        println!("cargo::rustc-link-arg=/MANIFEST:EMBED");
        println!(
            "cargo::rustc-link-arg=/MANIFESTINPUT:{}",
            manifest_path.display()
        );
    } else {
        tauri_build::build();
    }
}
