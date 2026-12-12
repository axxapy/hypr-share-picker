# hypr-share-picker demo

![A pointer selects a window, an entire display and a rectangular area on two monitors](assets/demo.gif)

This orphan branch holds the animation used by the [hypr-share-picker README](https://github.com/axxapy/hypr-share-picker/tree/master). The three examples show separate picker invocations. `demo.c` draws the desktop, labels, cursor and click effects with Cairo, adapting the two-monitor artwork from [freeze-shot](https://github.com/axxapy/freeze-shot/tree/demo). No live desktop, recorded screen or picker installation is needed.

## Regenerate

On little-endian Linux, install a C compiler, Bash, pkg-config, Cairo development headers, FFmpeg and the Adwaita Sans font. Run `./render.sh` to rebuild `assets/demo.gif` (1280×500, 25 fps, 250 frames, ten seconds). The script creates a global palette and loops the GIF indefinitely. Font, C library and encoder versions can affect the exact bytes.

To inspect a single frame at 4.5 seconds:

```sh
cc -O2 demo.c -o /tmp/hypr-picker-preview $(pkg-config --cflags --libs cairo) -lm
/tmp/hypr-picker-preview 4.5  # writes preview.png
```
