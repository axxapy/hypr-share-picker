# Standalone build and relinking

This executable incorporates the official Hyprlang 0.6.8 parser under the GNU Lesser General Public License version 3 and string helpers from Hyprutils 0.14.5 under the BSD 3-Clause license. See `licenses/` for the library licenses and GNU GPL v3. The picker's own source is MIT licensed. You may modify and relink the application with modified libraries and reverse engineer the combined work for debugging those modifications.

The `source/` directory contains the application source, Cargo lockfile, build instructions, and unmodified upstream source archives. From there, run `bash packaging/standalone.sh` to rebuild using the included archives. Cargo needs the locked Rust crates locally or access to crates.io. Use a recent Rust toolchain, GCC with C++23 `<print>` support and static libstdc++ and libgcc archives, and GNU binutils.

To substitute your own modified library sources, extract and edit them, then invoke Cargo directly. This bypasses the release script's archive checksum checks:

```sh
cd source
mkdir -p deps/{hyprlang,hyprutils}
for lib in hyprlang hyprutils; do
    tar -xzf "archives/$lib.tar.gz" --strip-components=1 -C "deps/$lib"
done
# Modify deps/hyprlang or deps/hyprutils as desired.
PICKER_STATIC_DEPS="$PWD/deps" cargo build --release --locked --features portable
./target/release/hypr-share-picker --check-config
```

The build uses `build.rs` to compile the C++ sources. Adjust the list there if your version needs other translation units. Replace the executable at your configured `custom_picker_binary` path to use your build. No signing key or service restart is required.
