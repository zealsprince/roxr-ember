# Ember

Ember is a renderer for [rox](https://github.com/zealsprince/rox), a desktop music player. A renderer is a separate program that rox runs to draw a render target, a picture on one of rox's Canvas panels, in time with the music. Ember's picture is a sphere of glowing, wound threads hanging in the dark, with smoke and flame rising off it: the bass swells the smoke, each kick throws tongues of flame, and the colours come from the playing track's cover.

## Requirements

- Linux, with a GPU and Vulkan driver that can bind `R16Float` 3D textures for storage. Each render target takes about 470 MB of video memory.
- macOS (Metal) and Windows (Direct3D 12) are untested. Ember has code for both that draws through rox's shared memory, but it has never been built or run on either.
- To build it: Nix with flakes, or Rust 1.90 or later. Without Nix, the binary needs the system's Vulkan loader (`libvulkan.so.1`), and the preview needs `pkg-config` and ALSA's development files. The flake's dev shell has all of these.

## Building

With Nix:

```sh
nix build
```

The package is `result/share/ember/`: `plugin.json` and the `ember` binary it names. The binary has the Vulkan loader's folder as its runpath, so it finds the loader on NixOS too.

With Cargo:

```sh
scripts/package.sh
```

This builds `ember` in release and lays out the same package in `dist/ember/`. Run inside `nix develop`, it writes the dev shell's Vulkan loader into the binary as its runpath, which only lasts as long as that store path is kept.

## Installing it into rox

1. In rox, turn on Enable Plugins at the top of Settings > Plugins, and press Reveal Folder to open the plugins folder.
2. Copy the package into that folder. From `scripts/package.sh` that's `dist/ember`. From `nix build` the files are read-only, so make the copy writable for rox to replace it later:
   ```sh
   cp -r result/share/ember <plugins folder>/ && chmod -R u+w <plugins folder>/ember
   ```
3. Restart rox. Ember lists under Renderers, switched off. Switch it on and confirm the card, which lists the signals Ember follows and says it gets the theme's colours and the playing track's cover.
4. Add a Canvas panel. With Panels > Design Mode on, right-click the empty stage and pick Add Render Target > Ember.
5. rox offers to add the signals below that its pool doesn't have yet. Accept, leave design mode and play something.

The plugins folder has to be on a filesystem that lets programs run. On one mounted `noexec` the start fails with "Permission denied".

## What it reacts to

rox works out signals from the audio as it plays and keeps them in a pool that every render target reads (Application > Signals). Ember draws from whatever the pool holds. It's at its best with these five, which its manifest names so rox can offer them:

| Name | Kind | Band | Drives |
|---|---|---|---|
| Bass | Band | 30 to 120 Hz | The seep of smoke and how hard heat lifts |
| Mids | Band | 250 Hz to 2 kHz | How fast the smoke winds round the sphere |
| Highs | Band | 2 to 8 kHz | How finely and busily the smoke curls |
| Level | Level | | The sphere's light |
| Kick | Onset | 30 to 120 Hz | Bursts of flame and a flash of the sphere's light |

Each is offered at Response 30% and Threshold 0%. Ember sorts bands by their lower frequency into low, mid and high, whatever they're named. A Trigger works in place of the Onset. An aggregate signal, if the pool has one, sets how fast the sphere and its emitters turn. Without one they turn with the seconds of music played.

On a loud master rox's onset rarely fires, so Ember also finds a beat of its own in the low band and throws flame on that. With nothing playing the scene settles into thin threads of smoke off a dim sphere. Dragging over the target orbits the camera, and it eases back to its own slow turn when you let go.

## Colours

Ember themes itself from the playing track's cover. It takes a few dominant colours from the cover and turns its built-in orange look to their hues, keeping the built-in lightness, so the fire still runs from a deep base to near-white at its hottest. A grey or near-black cover has too little colour to take and stays close to orange. With no cover, the colours come from rox's theme. A new cover eases in over a second.

## Previewing it without rox

The preview runs Ember in a window of its own, driven by an audio file it plays and analyses itself, or by a built-in synthetic piece when no file is given. Run it inside `nix develop`, or anywhere the requirements above are met:

```sh
cargo run --release --features preview --bin ember-preview -- [FILE]
```

It reads MP3, FLAC, WAV, Ogg Vorbis and AAC in MP4, and themes itself from the file's embedded cover. Drag to orbit, Space pauses the audio, R resets the smoke and Escape quits.

| Option | Does |
|---|---|
| `--mute` | Plays silence |
| `--no-audio-device` | Runs on a clock of its own, for a machine with no sound output |
| `--cover IMAGE` | Themes from a JPEG or PNG instead of the file's cover |
| `--no-cover` | Keeps the built-in orange |
| `--no-beat` | Leaves Ember's own beat out, so bursts come from the onset alone |

To render a track to images and make a video of it, with no window or sound card:

```sh
cargo run --release --features preview --bin ember-preview -- track.flac --frames 1800 --every 2 --size 1280x720 --start 60 --out frames
ffmpeg -framerate 30 -i frames/frame-%05d.ppm -c:v libx264 -pix_fmt yuv420p track.mp4
```

`--frames` counts 60 Hz steps from `--start` seconds, and `--every 2` keeps every second one, so this is 30 seconds of video at 30 frames a second. The images are PPM, numbered from `frame-00001.ppm`. `--size` runs from 16x16 to 3840x2160 and defaults to 1280x720. A file's render stops three seconds after the track ends.

Given a file and `--bursts` instead, the preview draws nothing and counts the bursts the track throws, with rox's onset alone and with Ember's beat added.

## Environment variables

Under rox, Ember reads these from rox's environment.

| Variable | Does |
|---|---|
| `EMBER_NO_TEXTURE=1` | Draws into rox's shared memory even when rox lends a GPU texture |
| `EMBER_FREEZE=<seconds>` | Holds the scene still from that many seconds on. With nothing playing the frame is the same on every run, so the two ways of drawing can be compared pixel for pixel |
| `WGPU_BACKEND`, `WGPU_ADAPTER_NAME` | wgpu's own: the graphics API (`vulkan`, `metal`, `dx12`) and part of the GPU's name. They apply whenever Ember isn't drawing into rox's texture. The preview window reads only `WGPU_BACKEND` |

Every ten seconds Ember writes a line to rox's log with its frame rate, its GPU timings, which way the frames went and the range each signal covered.

## How it works

Smoke, heat and fuel are a fluid simulation on a 3D grid around the sphere, stepped on the GPU on Ember's own 60 Hz clock. Each frame is ray-marched through that grid. rox lends Ember a block of shared memory for frames and, on Linux, a GPU texture. When the texture can be used, the draw's last pass writes straight into it and rox shows it with no copy through the CPU. Otherwise Ember reads each frame back from the GPU into the shared memory. The protocol is rox's renderer guide, `docs/03-implementation/11-renderers.md` in the rox repository. Ember implements it on its own and uses none of rox's code. Its own code opens no files and no network connections.
