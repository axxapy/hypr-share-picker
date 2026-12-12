# hypr-share-picker — a visual screen sharing picker for Hyprland

[![AUR: hypr-share-picker](https://img.shields.io/aur/version/hypr-share-picker?logo=archlinux&label=AUR)](https://aur.archlinux.org/packages/hypr-share-picker) [![AUR: hypr-share-picker-bin](https://img.shields.io/aur/version/hypr-share-picker-bin?logo=archlinux&label=AUR%20bin)](https://aur.archlinux.org/packages/hypr-share-picker-bin)

![Click a window, choose an entire display, or drag an area across a live two-monitor desktop](https://raw.githubusercontent.com/axxapy/hypr-share-picker/demo/assets/demo.gif)

Choose what to share directly on your desktop. When an app requests screen sharing through `xdg-desktop-portal-hyprland` (XDPH), a live overlay replaces the usual picker. No window list or mode menu. Inspired by [freeze-shot](https://github.com/axxapy/freeze-shot).

| To share       | Action                                                                                   |
| -------------- | ---------------------------------------------------------------------------------------- |
| A window       | Hover to see the title and highlighted bounds. Click to share the window itself.         |
| A monitor      | Hover over **Share entire display** at the top of that monitor, then click.              |
| A fixed region | Drag in either direction. The overlay shows the dimensions. Release to share that area.  |
| Nothing        | Press **Esc** or right-click to cancel.                                                  |

Selection is immediate on release. A window share follows that window; a region shows **everything that appears inside the rectangle**. The picker does not record, capture screenshots, or run in the background. XDPH handles the stream.

## Install

Requires a Hyprland session with its IPC sockets, system fonts and XDPH. The picker supports the window and output formats used by XDPH 1.4.1 and 1.5.0. It is not a generic Wayland or X11 picker.

### Standalone Linux binary

Download the archive and matching `.sha256` for your architecture (`x86_64` or `aarch64`) from [Releases](https://github.com/axxapy/hypr-share-picker/releases). From the download directory:

```sh
package="hypr-share-picker-linux-$(uname -m)"
sha256sum -c "$package.tar.gz.sha256"
tar -xzf "$package.tar.gz"
install -Dm755 "$package/hypr-share-picker" "$HOME/.local/bin/hypr-share-picker"
```

The portable build bundles the official Hyprlang parser, the Hyprutils string helpers it uses, libstdc++ and the GCC unwinding runtime. It still uses the host glibc and math library. The original v0.1.0 binaries also require `libgcc_s.so.1`. If your glibc is too old, build from source.

### Arch Linux

Choose [hypr-share-picker](https://aur.archlinux.org/packages/hypr-share-picker) to build from source with the system `libhyprlang`, or [hypr-share-picker-bin](https://aur.archlinux.org/packages/hypr-share-picker-bin) for the prebuilt standalone binary. Both install `/usr/bin/hypr-share-picker` without modifying your portal settings. To use a recipe from a release instead, extract `hypr-share-picker-aur.tar.gz` or `hypr-share-picker-bin-aur.tar.gz` into an empty directory, inspect `PKGBUILD`, then run `makepkg -si` as a regular user. The binary recipe archive is available starting with the first release after v0.1.0.

### From source

Install stable Rust, a C++23 compiler with `<print>` support, pkg-config, and the Hyprlang development files (≥0.5, tested with 0.6.8). On Arch use `rust`, `gcc`, `pkgconf` and `hyprlang`. Run from a checkout:

```sh
cargo build --release --locked
install -Dm755 target/release/hypr-share-picker "$HOME/.local/bin/hypr-share-picker"
```

## Try it before enabling it

```sh
hypr-share-picker --demo
```

Run this from inside Hyprland. The overlay is interactive, but **nothing is shared**. It prints a simulated selection to stderr using synthetic window handles. If `~/.local/bin` is not on your `PATH`, use the full path. The [README animation](https://github.com/axxapy/hypr-share-picker/tree/demo) is a separate illustration, not a recording of a real desktop.

## Enable it in XDPH

Edit `~/.config/hypr/xdph.conf`. Set `custom_picker_binary` in the existing `screencopy` block, or create it if absent. Use the absolute path printed by `command -v hypr-share-picker`. For a local installation, replace `YOUR_USER` below; for the Arch package use `/usr/bin/hypr-share-picker`.

```ini
screencopy {
    custom_picker_binary = /home/YOUR_USER/.local/bin/hypr-share-picker
}
```

The change takes effect the next time the portal starts. To apply it immediately, **finish any active shares first**. Restarting the portal interrupts them.

```sh
systemctl --user restart xdg-desktop-portal-hyprland.service
```

To restore the stock picker, remove the setting and restart the portal again. Previously remembered selections can bypass the picker. `hypr-share-picker` accepts `--allow-token` for compatibility but never requests that a choice be remembered.

## Customize the overlay

The optional file `~/.config/hypr/hypr-share-picker.conf` (under `$XDG_CONFIG_HOME` if set) is read on every launch. No restart is needed. The [example](hypr-share-picker.conf) lists the defaults. Override only the settings you want:

```ini
appearance {
    border_color = rgb(89b4fa)
    border_width = 3
    background_color = rgba(11111b94)
    font_family = Sans
    font_size = 14
    font_weight = 600
}

selection {
    drag_threshold = 6
}

labels {
    show_window_title = true
    show_instructions = true
    show_dimensions = true
}
```

Distances are in logical pixels. `border_width` accepts 0–32 (0 hides the outline), `font_size` 8–28, `font_weight` 100–900 in steps of 100, and `drag_threshold` 1–128. The threshold separates a click from a drag. Hyprlang variables, comments and `source = colors.conf` work; relative includes resolve against the including file. Absolute and `~/` paths are supported, not globs.

```sh
hypr-share-picker --check-config
```

This validates the configuration and prints the effective settings without connecting to Wayland. Invalid settings prevent a share from starting.

## Behavior and limitations

- XDPH accepts one target. A drag stays on its starting output. There is no stitched multi-monitor stream.
- Hit testing respects special workspaces and prioritizes floating and recently focused windows. The picker listens to `.socket2.sock` instead of periodically polling. It rechecks geometry on a window click; if the layout changed, the overlay redraws rather than sharing an unexpected window.
- XDPH supplies window handles when the picker opens. Windows without matching addresses cannot be selected. Reopen the picker to share a newly opened window. With XDPH 1.4.1 the picker obtains monitor geometry directly from Hyprland.
- Only the selection is written to stdout. Cancellation writes nothing. The picker cannot fix a stream that freezes after selection, including when resizing a shared window.
- Rendering uses native Wayland layer-shell, shared memory, viewporter, `wl_output` v4, `tiny-skia` and `cosmic-text`. Fractional scaling and cursor shape are used when advertised. GTK, Pango and Cairo are not required.

## Development and releases

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
# Optional: briefly show the overlay in a live Hyprland session, without sharing.
cargo test --locked live_overlay -- --ignored
```

Ordinary Cargo and Arch builds dynamically link the system parser. Run `bash packaging/arch.sh` from a clean committed checkout to generate `target/arch/PKGBUILD`, `.SRCINFO` and the source archive. Test it with `(cd target/arch && makepkg -f)`. To generate a downloadable recipe, pass the project URL and release asset directory URL as two HTTPS arguments to the script. Use its exact source tarball, not GitHub’s auto-generated archive.

For a portable build, use native GNU/Linux with Bash, GCC 14 or newer, static libstdc++ and libgcc archives, curl, GNU tar and binutils. Prepare the pinned Hyprlang 0.6.8 and Hyprutils 0.14.5 sources once, then select the `portable` Cargo feature:

```sh
bash packaging/prepare.sh
cargo build --locked --release --features portable
bash packaging/verify.sh standalone target/release/hypr-share-picker
```

`packaging/prepare.sh` verifies both archives and extracts them into `target/portable-deps`. It refuses to overwrite existing trees. `PICKER_STATIC_DEPS` can point to another prepared directory; it does not enable portable linking by itself. Cargo never downloads the native sources.

For the complete release archive and checksum under `target/`, run `bash packaging/standalone.sh --test` instead. It prepares fresh sources and enables `portable` automatically. Supply the GNU GPLv3 license text via `GPL3_LICENSE` if needed. To build offline, point `PICKER_ARCHIVES` at a directory containing `hyprlang.tar.gz` and `hyprutils.tar.gz` and cache the locked Rust crates first. See [relinking instructions](packaging/RELINK.md).

Pushes and pull requests to `master` run CI. Pushing a `vX.Y.Z` tag matching `Cargo.toml` creates a draft release. Publishing it starts native Linux x86-64 and ARM64 builds. The workflow attaches the standalone archives with relinking sources, checksums, the source tarball and both Arch recipes. The [independent demo branch](https://github.com/axxapy/hypr-share-picker/tree/demo) contains the GIF and its generator, keeping them out of source checkouts and release archives.

After a stable GitHub release uploads its assets, the **Update hypr-share-picker and hypr-share-picker-bin on AUR** job waits for approval in the `aur` environment. Review both recipes before approving. The job checks the latest release, tag commit, recipe digests and both existing AUR versions. Only the final step receives the dedicated `AUR_SSH_PRIVATE_KEY` environment secret. It uses hybrid ML-DSA-44 + Ed25519 authentication and a pinned AUR host key. Rerun only the failed job after a partial push: identical packages are skipped and changed same-version or older packages are refused. `bash .github/scripts/test-aur.sh` exercises these guards on Arch with local Git repositories and no credentials.

## License

[MIT](LICENSE) for the picker. Standalone archives also include the official parser and helper sources, their license texts and instructions for rebuilding with modified libraries.
