use std::{env, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=src/hyprlang.cpp");
    println!("cargo:rerun-if-env-changed=PICKER_STATIC_DEPS");
    let mut build = cc::Build::new();
    build.cpp(true).std("c++23").file("src/hyprlang.cpp");
    if let Some(root) = env::var_os("PICKER_STATIC_DEPS") {
        // Only packaging/standalone.sh sets this. No downloads in Cargo builds.
        let root = PathBuf::from(root);
        let lang = root.join("hyprlang");
        let utils = root.join("hyprutils");
        for dir in [&lang, &utils] {
            println!("cargo:rerun-if-changed={}", dir.display());
            build.include(dir.join("include"));
        }
        // CI's g++-14 may not be the system linker's default GCC version.
        let archive = build
            .get_compiler()
            .to_command()
            .arg("-print-file-name=libstdc++.a")
            .output()
            .expect("query static C++ runtime");
        let file = PathBuf::from(String::from_utf8(archive.stdout).unwrap().trim());
        assert!(
            archive.status.success() && file.is_file(),
            "install static libstdc++ for CXX"
        );
        println!(
            "cargo:rustc-link-search=native={}",
            file.parent().unwrap().display()
        );
        // The official parser uses only the string helpers, not Pixman or
        // Hyprutils' graphics/event loop code. Keep the upstream sources intact.
        build
            .define("HYPRLANG_INTERNAL", None)
            .file(lang.join("src/common.cpp"))
            .file(lang.join("src/config.cpp"))
            .cpp_link_stdlib("stdc++")
            .cpp_link_stdlib_static(true);
        for file in ["String.cpp", "VarList.cpp", "ConstVarList.cpp"] {
            build.file(utils.join("src/string").join(file));
        }
    } else {
        let lib = pkg_config::Config::new()
            .statik(false)
            .atleast_version("0.5.0")
            .probe("hyprlang")
            .expect("install hyprlang and pkg-config to build hypr-share-picker");
        build.includes(lib.include_paths);
    }
    build.compile("picker_config");
}
