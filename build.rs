use std::{env, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=src/hyprlang.cpp");
    let portable = env::var_os("CARGO_FEATURE_PORTABLE").is_some();
    let mut build = cc::Build::new();
    build.cpp(true).std("c++23").file("src/hyprlang.cpp");
    if portable {
        bundled_parser(&mut build);
    } else {
        let lib = pkg_config::Config::new()
            .statik(false)
            .atleast_version("0.5.0")
            .probe("hyprlang")
            .expect("install hyprlang and pkg-config to build hypr-share-picker");
        build.includes(lib.include_paths);
    }
    build.compile("picker_config");
    if portable {
        // Resolve C++ and Rust unwinding after libstdc++ but before rustc's -lgcc_s.
        println!("cargo:rustc-link-lib=static:-bundle=gcc_eh");
        println!("cargo:rustc-link-lib=static:-bundle=gcc");
    }
}

fn bundled_parser(build: &mut cc::Build) {
    println!("cargo:rerun-if-env-changed=PICKER_STATIC_DEPS");
    let root = env::var_os("PICKER_STATIC_DEPS")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("target/portable-deps"));
    for project in ["hyprlang", "hyprutils"] {
        let dir = root.join(project);
        assert!(
            dir.join("include").is_dir(),
            "missing {}; run bash packaging/prepare.sh first",
            dir.display()
        );
        println!("cargo:rerun-if-changed={}", dir.display());
        build.include(dir.join("include"));
    }

    // Only the upstream parser and its string helpers are needed, not Pixman.
    build
        .define("HYPRLANG_INTERNAL", None)
        .file(root.join("hyprlang/src/common.cpp"))
        .file(root.join("hyprlang/src/config.cpp"))
        .cpp_link_stdlib("stdc++")
        .cpp_link_stdlib_static(true);
    for file in ["String.cpp", "VarList.cpp", "ConstVarList.cpp"] {
        build.file(root.join("hyprutils/src/string").join(file));
    }

    // CI's g++-14 may not be the system linker's default GCC version.
    let compiler = build.get_compiler();
    for lib in ["libstdc++.a", "libgcc_eh.a", "libgcc.a"] {
        let archive = compiler
            .to_command()
            .arg(format!("-print-file-name={lib}"))
            .output()
            .expect("query static GCC runtime");
        let file = PathBuf::from(String::from_utf8(archive.stdout).unwrap().trim());
        assert!(
            archive.status.success() && file.is_file(),
            "install {lib} for CXX"
        );
        println!(
            "cargo:rustc-link-search=native={}",
            file.parent().unwrap().display()
        );
    }
}
