# Ember

A renderer for [rox](https://github.com/zealsprince/rox)'s render targets. A sphere of wound, glowing threads hangs in the dark, and smoke and flame simulated on the GPU rise off it with the music. The bass swells the smoke and stands the column taller, each hit throws tongues of flame that leap, redden and leave smoke behind, the mids wind it round the sphere and the highs make it busier. The colours come from the playing track's cover. With nothing playing it settles into thin threads of smoke off a dim sphere.

rox starts Ember once per render target and writes it lines on stdin: the signal pool, the signals with the playing position, the pointer, pause, the theme's colours and a note each time the cover changes. It lends Ember a block of shared memory for frames, a second one holding the cover as pixels, which Ember maps read-only, and on Linux a GPU texture. Ember steps and draws on its own 60 Hz clock. On Linux the draw's last pass writes straight into rox's texture. Elsewhere, or when the texture can't be used, it reads each frame back from the GPU into one of the frame block's two slots. Either way it announces the frame on stdout. The protocol is rox's renderers guide, `docs/03-implementation/11-renderers.md` in the rox repo. Ember implements it on its own and shares no code with rox. It opens no network connection and reads no file outside its folder.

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

The scene takes its colours from the file's embedded cover, the way it takes them from rox's. `--cover image.jpg` themes it from a JPEG or PNG instead, and `--no-cover` keeps the built-in orange. `--no-beat` leaves Ember's own beat out, so the bursts come from the onset alone.

To render a track to images without a window or a sound card:

```sh
cargo run --release --features preview --bin ember-preview -- track.flac --frames 1800 --every 2 --size 1280x720 --start 60 --out frames
ffmpeg -framerate 30 -i frames/frame-%05d.ppm -c:v libx264 -pix_fmt yuv420p track.mp4
```

`--frames` counts 60 Hz steps from `--start` seconds, `--every 2` keeps every second one for 30 frames a second, and the scene runs for up to five seconds before the start so the smoke is there. A line a second shows the values the scene got, and the last line the range each covered and the sim, draw and readback costs.

To count the bursts a track throws without drawing anything:

```sh
cargo run --release --features preview --bin ember-preview -- track.flac --bursts
```

It prints the bursts with rox's onset alone and with Ember's beat added, the low band's quickest strong repeat as a rough measure of the pulse, and the count, level and low band for every 15 seconds.

The preview works the five signals below out of the audio the way rox's guide describes them: the loudest bin of a 2048-point FFT in each band, in decibels from -66 to -12, smoothed at Response 30%, and an onset on the low band. They reach the scene through the same mapping as rox's lines. The guide gives Response's rates only at 0% and 100% and doesn't say how fast the onset's average moves or when it re-arms. Those follow rox's own signal code.

The preview's code and its crates build only with `--features preview`, into its own binary. The renderer rox runs has none of it.

Three examples run the scene without rox:

- `cargo run --release --example clip -- show 960 540 --video --every 2 | ffmpeg -f rawvideo -pix_fmt rgb24 -s 960x540 -r 30 -i - show.mp4` renders a scripted piece of music (rest, a pad, a build, a drop, sparse hits, then the music stopping) through Ember's own signal mapping. `kick` is a 120 bpm kick train and `drag` drags the camera. `--stills DIR 3.5,21.04` writes PPM stills at those seconds.
- `cargo run --release --example sim_dump -- stress 120` holds every extreme for two minutes of simulated time and checks the fields stay finite and bounded. `time` prints each pass's GPU time.
- `cargo run --release --example readback` times reading a frame back from the GPU. On a GPU with resizable BAR the readback has to come from host-cached memory, which wgpu picks for a buffer that's only mapped for reading. A frame should copy in a millisecond or two. Tens of milliseconds means uncached memory.

## Installing it into rox

1. Turn on Enable Plugins at the top of Settings > Plugins, and press Reveal Folder there.
2. Copy the package into that plugins folder and restart rox. Ember lists under Renderers, switched off. From `nix build`, the files come out of the store read-only, so make the copy writable for rox to replace it later: `cp -r result/share/ember <plugins folder>/ && chmod -R u+w <plugins folder>/ember`. From `scripts/package.sh`, copy `dist/ember`.
3. Switch it on and confirm the card. It lists the signals Ember follows and says Ember gets the theme's colours and the playing track's cover.
4. Add a Canvas panel. With Panels > Design Mode on, right-click the empty stage and pick Add Render Target > Ember.
5. rox offers to add the signals below that the pool doesn't have yet. Press Add, leave design mode and play something.

The plugins folder has to be on a filesystem that lets programs run. On one mounted `noexec` the start fails with "Permission denied".

## Signals

Ember draws from whatever signals the canvas's pool holds, and it's at its best with these five. Its manifest names them, so rox offers to add the ones the pool lacks when you add the target, and the target's inspector keeps an Add Signals button while any are missing. They can also be added by hand under Application > Signals > Add Signal:

| Name | Source | Low Bound | High Bound | Response | Threshold | Drives |
|---|---|---|---|---|---|---|
| Bass | Band | 30 Hz | 120 Hz | 30% | 0% | The seep of smoke and how hard heat lifts |
| Mids | Band | 250 Hz | 2.0 kHz | 30% | 0% | How fast the smoke winds round the sphere |
| Highs | Band | 2.0 kHz | 8.0 kHz | 30% | 0% | How finely and busily the smoke curls |
| Level | Level | | | 30% | 0% | The sphere's light |
| Kick | Onset | 30 Hz | 120 Hz | 30% | 0% | Bursts of flame and a flash of the sphere's light |

Bands sort by their lower frequency into low, mid and high, whatever order they're in. A Trigger works in place of the Onset, and a Total gives the phase the sphere and its emitters turn with. Without one, they turn with the seconds of music played.

Ember tells the kinds apart by the `kind`, `low` and `high` each pool entry carries, and by the name when an entry has no kind: `band 30-120 Hz`, `level`, `onset ...`, `trigger ...` and `total of ...` are the names rox gives a signal the user hasn't named. A pool of named signals with no kinds gives its first three as low, mid and high. A kind Ember doesn't know is a plain value. An empty pool leaves everything at rest.

Bursts come from the onset and from a beat Ember finds in the low band itself. On a loud master rox's onset rarely fires: a kick that rings through most of a beat never jumps far above its band's own average. Ember's beat measures how far the low band climbs above where it sat a tenth of a second before, against how far it usually climbs, and fires when a climb is twice the usual. It can't fire more than eight times a second, and it stays quiet when the music is quiet or the band is low in its own recent range, so a soft passage doesn't turn busy. When rox's onset fires, that counts as the beat, so one kick throws one burst. A track whose bass sits at the top of rox's range the whole time, as a heavily limited master's can, gives the beat nothing to find either.

A band in rox is a peak in decibels, and a loud master holds its bass at or near 1 for minutes. So half of each band and the level is its place between the lowest and highest it has been over the last few bars: a beat inside a loud passage still swings the scene, a quiet passage after a loud one reads quiet at once, and a steady loud passage settles to about half. Each input then eases on its way in, quick to rise and slower to fall, so one frame's reading never jumps the scene. An onset isn't eased: the first frame of a hit fires the burst. When rox stops sending signals, as it does a second after playback stops, the readings count as silence and the scene settles back to rest in about two seconds.

The pointer drags the camera round the sphere while it's pressed over the target, and the camera eases back to its own slow turn once it's let go.

## Colours

The built-in look is orange fire on near-black. Given the playing track's cover, Ember reduces it to a few dominant colours, weighting saturated pixels up and near-black ones down, and builds the look from them on a thread of its own. Every colour of the look is a built-in one turned to a hue from the cover, keeping its lightness and how saturated it is for that lightness, so the fire still runs from a deep shade at its base to near-white at its hottest:

- The fire's base takes the cover's main colour, its middle the most saturated one, and its hottest parts climb towards yellow as fire does, part of the way to the cover's lightest colour.
- The sphere's threads take the same family, leaning lighter, and the lamp at its centre the lightest colour.
- The smoke away from the fire takes the cover's second colour, muted, or the main colour's complement when the cover has only one.
- A hue whose full colour is darker than orange's, blue above all, sinks the base of the ramp with it, so blue fire doesn't wash out.

A grey or nearly black cover has too little colour to take, and the look leans back to the built-in orange instead of drawing grey fire. A pale or very bright cover can't lift the base of the flame, since the lightness of every stop is the built-in look's. With no cover, the colours come from rox's theme: the cover's colours when song theming is on, or else the theme's accent. A new cover eases in over a second.

The background stays near-black, tinted by the cover's main colour. Under a light theme it lifts to a charcoal in the hue of the theme's text, so the target reads as a dark panel in a light window, since flame drawn over a light ground loses its glow.

## Drawing into rox's texture

On Linux rox lends Ember a GPU texture and shows it with no copy through the CPU. Ember reads hello before it picks a device, takes the Vulkan device whose UUIDs match rox's, makes the image hello describes and imports rox's memory into it. Each frame takes the image from rox's queue, draws into it, hands it back and waits for the GPU before it announces the frame. Nothing is read back and no slot is written.

When the texture can't be used, Ember draws into the shared memory slots instead and writes one line to rox's log saying why: rox lent none, no device has rox's UUIDs, the image wants other memory than rox allocated, the import fails, or a frame on the texture fails partway through a session. On macOS and Windows Ember always draws into the slots.

Two environment variables, read from rox's environment, are for testing:

- `EMBER_NO_TEXTURE=1` leaves a lent texture alone and draws into the slots.
- `EMBER_FREEZE=<seconds>` holds the scene still after that many seconds and draws the same frame from then on, grain included. With nothing playing the scene is the same at the same second on every run, so a frame from the texture can be compared with one from the slots pixel for pixel.

## Costs

Drawing into the slots, measured 2026-11-25 on a Ryzen 9 5950X and a Radeon RX 6800 XT (RADV, Mesa 26.1.8, Linux 6.18.64), with a release build of rox on a headless 1920x1080 sway and a release build of Ember, while a test track with quiet passages, a build and a 120 bpm drop played. No compiler ran during any of them. Sim and draw are Ember's GPU time from timestamps, readback is its copy from the mapped buffer into rox's slot, and the frame rate is what Ember published. rox's UI thread is `roxctl frames` over three runs of 3 s. CPU is percent of one core over 10 s. GPU busy is `gpu_busy_percent`, which read 0% with nothing of rox or Ember running.

| Targets | Sim | Draw | Readback | Ember CPU | rox CPU | GPU busy | rox UI thread, mean and worst | Frames a second | Load |
|---|---|---|---|---|---|---|---|---|---|
| 1 at 1280x720 | 4.4 ms | 1.5 ms | 0.33 ms | 6% | 8% | 39% | 0.80 ms, 1.9 ms | 60 | 1.31 |
| 1 at 1920x1080 | 4.6 ms | 3.3 ms | 0.88 ms | 11% | 13% | 54% | 1.19 ms, 2.1 ms | 60 | 0.74 |
| 2 at 1280x720 | 3.9 to 4.2 ms | 1.4 to 1.6 ms | 0.40 to 0.67 ms | 11% each | 20% | 79% | 1.77 ms, 4.4 ms | 60 each | 1.41 |
| 2 at 1920x1080 | 3.6 ms | 2.0 to 2.3 ms | 0.85 to 1.05 ms | 11% to 12% each | 23% | 81% | 1.90 ms, 3.4 ms | 60 each | 0.81 |

The texture against the slots, one target, measured the same day on the same machine and rox, while a test track of a ringing 140 bpm kick played. Here the readback column is zero on the texture, and GPU wait is the whole wait for the frame's submission, simulation included. Both paths drew the same frame to the same pixels: with `EMBER_FREEZE` set and nothing playing, rox's display of the target was identical in every pixel between the two.

| Target | Path | Sim | Draw | GPU wait | Readback | Ember CPU | rox CPU | rox UI thread, mean and worst | Frames a second | Load |
|---|---|---|---|---|---|---|---|---|---|---|
| 1920x1080 | texture | 4.6 ms | 3.3 ms | 8.1 ms | 0 | 4.6% | 5.5% | 0.64 ms, 1.04 ms | 60 | 0.36 |
| 1920x1080 | slots | 4.5 ms | 3.3 ms | 8.2 ms | 0.83 ms | 10.0% | 12.7% | 1.17 ms, 2.06 ms | 60 | 0.77 |
| 3840x2160 | texture | 3.9 ms | 9.6 ms | 13.4 ms | 0 | 4.4% | 5.2% | 0.61 ms, 1.00 ms | 60 | 0.52 |
| 3840x2160 | slots | 3.3 ms | 7.6 ms | 12.3 ms | 2.59 ms | 21.7% | 32.9% | 3.08 ms, 5.86 ms | 60 | 0.51 |

The simulation alone, stepped back to back by `sim_dump time`, takes 3.2 ms a step. In rox it takes longer, and less with two targets than with one, which suggests the GPU clocks down between frames when it's lightly loaded.

Over ten minutes with two targets at 1280x720 and music playing, each Ember held 70 MB of memory and 470 MB of video memory at every sample, 20 s apart.

Ember logs a line to rox's log every ten seconds with these figures, which path the frames went by, the range each input covered and the bursts, so a log shows whether a track's dynamics reach the scene:

```
600 frames in 10.0 s (60.0 a second) into the texture, sim 4.60 ms, draw 3.33 ms, gpu wait 8.13 ms, readback 0.00 ms, low 0.48-0.62 mid 0.28-0.33 high 0.00-0.00 level 0.48-0.57, bursts 24 (24 on Ember's beat)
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
| `libc` | Mapping the blocks rox lends as fds, on Unix. |
| `windows-sys` | Mapping the section handles rox duplicates in, on Windows. |
| `ash` | Importing rox's GPU texture through wgpu-hal's Vulkan objects, on Unix outside macOS. The same ash wgpu-hal is built on, so it adds no crate. |

The preview's, with `--features preview` only:

| Crate | For |
|---|---|
| `winit` | The window, its events and a handle wgpu makes a surface from. The usual window crate for wgpu, on Wayland, X11, macOS and Windows. |
| `symphonia` | Decoding the audio file, in pure Rust with no system library, trimmed to MP3, FLAC, WAV, Ogg Vorbis and AAC, and reading the cover the file carries. |
| `cpal` | Playing it on the default output, so what's heard is what's drawn. Its clock is the samples the card has taken. ALSA on Linux. |
| `realfft` | The 2048-point FFT of real samples the signals come from. A thin layer over `rustfft` that does a real transform in half the work. |
| `zune-jpeg`, `png` | Decoding the cover the preview themes from, a file's own or `--cover`'s. Covers are JPEG or PNG, and the renderer gets its cover from rox as pixels. |
