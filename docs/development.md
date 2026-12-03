# Development

## The preview

Runs Ember in a window of its own, driven by an audio file or, with none, a built-in synthetic piece. Run it inside `nix develop`.

```sh
cargo run --release --features preview --bin roxr-ember-preview -- [FILE] [OPTIONS]
```

In the window, Space pauses, R resets the gas, M steps to the next scene, 1 to 9 pick one and Escape quits.

| Option | Does |
|---|---|
| `--mute` | Plays silence |
| `--no-audio-device` | Runs on its own clock, with no sound output |
| `--cover IMAGE` | Takes colours from a JPEG or PNG instead of the file's cover |
| `--no-cover` | Draws as if the track had no cover |
| `--palette ACCENT,HIGHLIGHT[,BACKGROUND][@SECONDS]` | Stands in for rox's theme, colours as `#rrggbb`. Repeats, with `@SECONDS` in a render |
| `--colours cover\|palette\|own` | The Colours setting |
| `--mode jets\|row\|vortex\|rings\|head\|ribbons\|circuit\|fission\|tendrils\|storm\|reef\|swarm\|mandala\|ink` | Holds one scene. Without it the preview is on Auto |
| `--set KEY=VALUE[@SECONDS]` | A setting by its key in `renderer.json`. Repeats, with `@SECONDS` in a render |
| `--no-beat` | Leaves Ember's own beat out |
| `--no-spectrum` | Leaves the spectrum out, so the jets follow the three bands |
| `--reduce peak\|mean` | Has every jet follow its slice's loudest note or its mean |

### Rendering to images

```sh
cargo run --release --features preview --bin roxr-ember-preview -- track.flac --frames 1800 --every 2 --size 1280x720 --start 60 --out frames
ffmpeg -framerate 30 -i frames/frame-%05d.ppm -c:v libx264 -pix_fmt yuv420p track.mp4
```

| Option | Does |
|---|---|
| `--frames N` | Renders N steps at 60 Hz, no window or sound card. Needs `--out` |
| `--out DIR` | Writes PPM images, from `frame-00001.ppm` |
| `--every K` | Keeps every Kth frame |
| `--start SECONDS` | Starts that far into the file |
| `--size WxH` | 16x16 to 3840x2160, 1280x720 by default |
| `--resize WxH@SECONDS` | Changes size partway. Repeats |
| `--pointer GESTURE` | `hover@S=X,Y`, `click@S=X,Y`, `stir@S=X,Y,X2,Y2,SECONDS`, `orbit@S=X,Y,X2,Y2,SECONDS`, `scroll@S=LINES`, `reset@S` or `leave@S`, X and Y 0 to 1 from the top-left. Repeats |
| `--pause FROM-TO` | Pauses the music for that span. Repeats |
| `--log-every N` | Frames between log lines, 60 by default |

### Analysis without drawing

| Option | Does |
|---|---|
| `FILE --sections` | Prints where Auto hears sections and which scene it changes to |
| `FILE --bursts` | Counts flares and jet movement five ways. Narrows with `--start` and `--frames` |
| `FILE --row SECONDS` | Prints the spectrum's 128-bin log row at that second |

## Environment variables

Under rox, list any you set in `ROX_PLUGIN_ENV`, as in `ROX_PLUGIN_ENV=EMBER_MODE,EMBER_NO_SPECTRUM`.

| Variable | Does |
|---|---|
| `EMBER_MODE=jets\|row\|...\|ink` | Overrides the Scene setting |
| `EMBER_COLOURS=cover\|palette\|own` | Overrides the Colours setting |
| `EMBER_HOST=panel\|target\|backdrop` | Overrides the host in rox's `hello` |
| `EMBER_NO_TEXTURE=1` | Draws into shared memory even when rox lends a GPU texture |
| `EMBER_NO_SPECTRUM=1` | Ignores rox's spectrum |
| `EMBER_FREEZE=SECONDS` | Holds the scene still from that second on |
| `WGPU_BACKEND`, `WGPU_ADAPTER_NAME` | wgpu's API and adapter choice, when Ember isn't drawing into rox's texture. The preview window reads only `WGPU_BACKEND` |

## The packer

Both scripts run the packer in `xtask/`, which is also `cargo xtask`.

| Command | Does |
|---|---|
| `cargo xtask pack [--out DIR] [--complete] [--tag TAG] KEY=BINARY...` | Packs `DIR/zealsprince-ember.roxr` and `DIR/SHA256SUMS`, `dist` by default. `--complete` needs every platform `renderer.json` lists, `--tag` a tag of `v` and the version |
| `cargo xtask verify FILE [--rox ROX]` | Checks a `.roxr`, and with `--rox` runs that rox's `--check` on it |
| `cargo xtask version [--tag TAG]` | Checks `Cargo.toml` and `renderer.json` carry the same version, and the tag with them |
| `cargo xtask platform` | Prints this machine's platform key |
