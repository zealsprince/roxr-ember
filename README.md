# Ember

A renderer for [rox](https://github.com/zealsprince/rox)'s render targets. A sphere of wound, glowing threads hangs in the dark, and smoke and flame simulated on the GPU rise off it with the music. The bass swells the smoke and stands the column taller, each hit throws tongues of flame that leap, redden and leave smoke behind, the mids wind it round the sphere and the highs make it busier. With nothing playing it settles into thin threads of smoke off a dim sphere.

rox starts Ember once per render target, lends it a block of shared memory and writes it lines on stdin: the signal pool, the signals with the playing position, the pointer and pause. Ember steps and draws on its own 60 Hz clock, reads each frame back from the GPU into one of the block's two slots and announces it on stdout. The protocol is rox's renderers guide, `docs/03-implementation/11-renderers.md` in the rox repo. Ember implements it on its own and shares no code with rox. It opens no network connection and reads no file outside its folder.

## Requirements

- A GPU with Vulkan on Linux, Metal on macOS or Direct3D 12 on Windows, that can bind `R16Float` 3D textures for storage. Each target takes about 470 MB of video memory.
- Nix with flakes, or stable Rust. The flake's dev shell has Rust, and on Linux puts the Vulkan loader on the library path and has ALSA for the preview.

## Building

With Nix:

```sh
nix build
```

`result/share/ember/` is the package: `plugin.json` and the `ember` binary it names. On Linux the binary carries the Vulkan loader's folder as its runpath, so it finds the loader wherever rox starts it, NixOS included. Use this one on NixOS.

Without Nix, or inside the dev shell:

```sh
scripts/package.sh
```

That builds in release and lays out the same package in `dist/ember/`. Run inside `nix develop`, it gives the binary the dev shell's loader as its runpath, which lasts as long as that shell is kept. On other Linux systems the binary finds the system's `libvulkan.so.1`.

## Previewing it without rox

```sh
cargo run --release --features preview --bin ember-preview -- [audio file]
```

opens a window showing Ember at the window's size, driven by the audio file, which it plays and analyses itself, or by a built-in synthetic piece with no file. Drag to orbit, space pauses the audio, R resets the smoke and Escape quits. `--mute` plays silence and `--no-audio-device` runs on a clock of its own, for a machine with no sound card. It reads MP3, FLAC, WAV, Ogg Vorbis and AAC in MP4.

To render a track to images without a window or a sound card:

```sh
cargo run --release --features preview --bin ember-preview -- track.flac --frames 1800 --every 2 --size 1280x720 --start 60 --out frames
ffmpeg -framerate 30 -i frames/frame-%05d.ppm -c:v libx264 -pix_fmt yuv420p track.mp4
```

`--frames` counts 60 Hz steps from `--start` seconds, `--every 2` keeps every second one for 30 frames a second, and the scene runs for up to five seconds before the start so the smoke is there. A line a second shows the values the scene got, and the last line the range each covered and the sim, draw and readback costs.

The preview works the five signals below out of the audio the way rox's guide describes them: the loudest bin of a 2048-point FFT in each band, in decibels from -66 to -12, smoothed at Response 30%, and an onset on the low band. They reach the scene through the same mapping as rox's lines. The guide gives Response's rates only at 0% and 100% and doesn't say how fast the onset's average moves or when it re-arms, so those are guesses, and a scene tuned here can differ a little in rox in how fast a band falls and how often a dense kick pattern fires a burst.

The preview's code and its crates build only with `--features preview`, into its own binary. The renderer rox runs has none of it.

Three examples run the scene without rox:

- `cargo run --release --example clip -- show 960 540 --video --every 2 | ffmpeg -f rawvideo -pix_fmt rgb24 -s 960x540 -r 30 -i - show.mp4` renders a scripted piece of music (rest, a pad, a build, a drop, sparse hits, then the music stopping) through Ember's own signal mapping. `kick` is a 120 bpm kick train and `drag` drags the camera. `--stills DIR 3.5,21.04` writes PPM stills at those seconds.
- `cargo run --release --example sim_dump -- stress 120` holds every extreme for two minutes of simulated time and checks the fields stay finite and bounded. `time` prints each pass's GPU time.
- `cargo run --release --example readback` times reading a frame back from the GPU. On a GPU with resizable BAR the readback has to come from host-cached memory, which wgpu picks for a buffer that's only mapped for reading. A frame should copy in a millisecond or two. Tens of milliseconds means uncached memory.

## Installing it into rox

1. Turn on Enable Plugins at the top of Settings > Plugins, and press Reveal Folder there.
2. Copy the package into that plugins folder and restart rox. Ember lists under Renderers, switched off. From `nix build`, the files come out of the store read-only, so make the copy writable for rox to replace it later: `cp -r result/share/ember <plugins folder>/ && chmod -R u+w <plugins folder>/ember`. From `scripts/package.sh`, copy `dist/ember`.
3. Switch it on and confirm the card.
4. Add a Canvas panel. With Panels > Design Mode on, right-click the empty stage and pick Add Render Target > Ember.
5. Add the signals below, leave design mode and play something.

The plugins folder has to be on a filesystem that lets programs run. On one mounted `noexec` the start fails with "Permission denied".

## Signals

Ember draws from whatever signals the canvas's pool holds, and it's at its best with these five. Add each under Application > Signals > Add Signal:

| Source | Low Bound | High Bound | Response | Threshold | Drives |
|---|---|---|---|---|---|
| Band | 30 Hz | 120 Hz | 30% | 0% | The seep of smoke and how hard heat lifts |
| Band | 250 Hz | 2.0 kHz | 30% | 0% | How fast the smoke winds round the sphere |
| Band | 2.0 kHz | 8.0 kHz | 30% | 0% | How finely and busily the smoke curls |
| Level | | | 30% | 0% | The sphere's light |
| Onset | 30 Hz | 120 Hz | 30% | 0% | Bursts of flame and a flash of the sphere's light |

Bands sort by their lower frequency into low, mid and high, whatever order they're in. A Trigger works in place of the Onset, and a Total gives the phase the sphere and its emitters turn with. Without one, they turn with the seconds of music played.

Ember tells the kinds apart by the `kind`, `low` and `high` each pool entry carries, and by the name when an entry has no kind: `band 30-120 Hz`, `level`, `onset ...`, `trigger ...` and `total of ...` are the names rox gives a signal the user hasn't named. A pool of named signals with no kinds gives its first three as low, mid and high. A kind Ember doesn't know is a plain value. An empty pool leaves everything at rest.

A band in rox is a peak in decibels, and a loud master holds its bass at or near 1 for minutes. So half of each band and the level is its place between the lowest and highest it has been over the last few bars: a beat inside a loud passage still swings the scene, a quiet passage after a loud one reads quiet at once, and a steady loud passage settles to about half. Each input then eases on its way in, quick to rise and slower to fall, so one frame's reading never jumps the scene. An onset isn't eased: the first frame of a hit fires the burst. When rox stops sending signals, as it does a second after playback stops, the readings count as silence and the scene settles back to rest in about two seconds.

The pointer drags the camera round the sphere while it's pressed over the target, and the camera eases back to its own slow turn once it's let go.

## Costs

Measured 2026-11-25 on a Ryzen 9 5950X and a Radeon RX 6800 XT (RADV, Mesa 26.1.8, Linux 6.18.64), with a release build of rox on a headless 1920x1080 sway and a release build of Ember, while a test track with quiet passages, a build and a 120 bpm drop played. No compiler ran during any of them. Sim and draw are Ember's GPU time from timestamps, readback is its copy from the mapped buffer into rox's slot, and the frame rate is what Ember published. rox's UI thread is `roxctl frames` over three runs of 3 s. CPU is percent of one core over 10 s. GPU busy is `gpu_busy_percent`, which read 0% with nothing of rox or Ember running.

| Targets | Sim | Draw | Readback | Ember CPU | rox CPU | GPU busy | rox UI thread, mean and worst | Frames a second | Load |
|---|---|---|---|---|---|---|---|---|---|
| 1 at 1280x720 | 4.4 ms | 1.5 ms | 0.33 ms | 6% | 8% | 39% | 0.80 ms, 1.9 ms | 60 | 1.31 |
| 1 at 1920x1080 | 4.6 ms | 3.3 ms | 0.88 ms | 11% | 13% | 54% | 1.19 ms, 2.1 ms | 60 | 0.74 |
| 2 at 1280x720 | 3.9 to 4.2 ms | 1.4 to 1.6 ms | 0.40 to 0.67 ms | 11% each | 20% | 79% | 1.77 ms, 4.4 ms | 60 each | 1.41 |
| 2 at 1920x1080 | 3.6 ms | 2.0 to 2.3 ms | 0.85 to 1.05 ms | 11% to 12% each | 23% | 81% | 1.90 ms, 3.4 ms | 60 each | 0.81 |

The simulation alone, stepped back to back by `sim_dump time`, takes 3.2 ms a step. In rox it takes longer, and less with two targets than with one, which suggests the GPU clocks down between frames when it's lightly loaded.

Over ten minutes with two targets at 1280x720 and music playing, each Ember held 70 MB of memory and 470 MB of video memory at every sample, 20 s apart.

Ember logs a line to rox's log every ten seconds with these figures and the range each input covered, so a log shows whether a track's dynamics reach the scene:

```
600 frames in 10.0 s (60.0 a second), sim 4.36 ms, draw 1.48 ms, gpu wait 6.05 ms, readback 0.34 ms, low 0.21-0.68 mid 0.26-0.50 high 0.00-0.02 level 0.31-0.70, bursts 11
```

## Dependencies

| Crate | For |
|---|---|
| `wgpu` | The GPU: compute, 3D float textures and mapped readback on Vulkan, Metal and Direct3D 12. GL and WebGPU are off. |
| `pollster` | Blocking on wgpu's adapter and device requests. |
| `bytemuck` | Uniform structs as bytes. |
| `glam` | The camera's matrices. |
| `serde`, `serde_json` | rox's lines. |
| `log` | wgpu's warnings, routed to stderr, which lands in rox's log. |
| `libc` | Mapping the block rox lends as fd 3, on Unix. |
| `windows-sys` | Mapping the section handle rox duplicates in, on Windows. |

The preview's, with `--features preview` only:

| Crate | For |
|---|---|
| `winit` | The window, its events and a handle wgpu makes a surface from. The usual window crate for wgpu, on Wayland, X11, macOS and Windows. |
| `symphonia` | Decoding the audio file, in pure Rust with no system library, trimmed to MP3, FLAC, WAV, Ogg Vorbis and AAC. |
| `cpal` | Playing it on the default output, so what's heard is what's drawn. Its clock is the samples the card has taken. ALSA on Linux. |
| `realfft` | The 2048-point FFT of real samples the signals come from. A thin layer over `rustfft` that does a real transform in half the work. |
