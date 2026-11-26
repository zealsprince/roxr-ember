# roxr-ember

Ember is a renderer for [rox](https://github.com/zealsprince/rox), a desktop music player. A renderer is a separate program that rox runs to draw a render target, a picture on one of rox's Canvas panels, in time with the music. Ember's picture is a dark sphere hanging in the dark, throwing jets of glowing gas out in every direction. The jets make a spectrum around it: the bass jets on one side, the highs on the other, each as long and bright as its band is loud, breaking into curls and ribbons as they go. A kick makes the bass jets flare. The colours come from the playing track's cover, from rox's theme, or from Ember's own spectrum.

## Requirements

- Linux, with a GPU and Vulkan driver that can bind `R16Float` 3D textures for storage. Each render target takes about 730 MB of video memory.
- macOS (Metal) and Windows (Direct3D 12) are untested. Ember has code for both that draws through rox's shared memory, but it has never been built or run on either.
- To build it: Nix with flakes, or Rust 1.90 or later. Without Nix, the binary needs the system's Vulkan loader (`libvulkan.so.1`), and the preview needs `pkg-config` and ALSA's development files. The flake's dev shell has all of these.

## Building

With Nix:

```sh
nix build
```

The package is `result/share/roxr-ember/`: `plugin.json` and the `roxr-ember` binary it names. The binary has the Vulkan loader's folder as its runpath, so it finds the loader on NixOS too.

With Cargo:

```sh
scripts/package.sh
```

This builds `roxr-ember` in release and lays out the same package in `dist/roxr-ember/`. Run inside `nix develop`, it writes the dev shell's Vulkan loader into the binary as its runpath, which only lasts as long as that store path is kept.

## Installing it into rox

1. In rox, turn on Enable Plugins at the top of Settings > Plugins, and press Reveal Folder to open the plugins folder.
2. Copy the package into that folder. From `scripts/package.sh` that's `dist/roxr-ember`. From `nix build` the files are read-only, so make the copy writable for rox to replace it later:
   ```sh
   cp -r result/share/roxr-ember <plugins folder>/ && chmod -R u+w <plugins folder>/roxr-ember
   ```
3. Restart rox. Ember lists under Renderers, switched off. Switch it on and confirm the card, which lists the signals Ember follows and says it gets the theme's colours and the playing track's cover.
4. Add a Canvas panel. With Panels > Design Mode on, right-click the empty stage and pick Add Render Target > Ember.
5. rox offers to add the signals below that its pool doesn't have yet. Accept, leave design mode and play something.

The plugins folder has to be on a filesystem that lets programs run. On one mounted `noexec` the start fails with "Permission denied".

## What it reacts to

rox works out signals from the audio as it plays and keeps them in a pool that every render target reads (Application > Signals). Ember draws from whatever the pool holds. It's at its best with these five, which its manifest names so rox can offer them:

| Name | Kind | Band | Drives |
|---|---|---|---|
| Bass | Band | 30 to 120 Hz | The jets on the bass side of the sphere |
| Mids | Band | 250 Hz to 2 kHz | The jets in the middle of the spectrum, and how fast the gas swirls |
| Highs | Band | 2 to 8 kHz | The jets on the highs' side, and how hard the gas curls and folds |
| Level | Level | | How loud every jet can get |
| Kick | Onset | 30 to 120 Hz | A flare of the bass jets and a kick to the swirl |

Each is offered at Response 30% and Threshold 0%. Ember sorts bands by their lower frequency into low, mid and high, whatever they're named. A Trigger or a Beat works in place of the Onset. An aggregate signal, if the pool has one, sets how fast the jets turn round the sphere. Without one they turn with the seconds of music played.

Each band is read against its own range over the last few seconds as well as its value, so on a loud master that holds the bass near the top a kick still swings the bass jets. On such a master rox's onset rarely fires, so Ember also finds a beat of its own in the low band and flares on that. With nothing playing the jets breathe, slow and calm, a little brighter than in a quiet passage so the scene stays clearly lit. Dragging over the target turns the camera, and it eases back to its own slow tumble when you let go.

## Colours

Each jet takes a colour from its place along the spectrum, and its gas keeps that colour, so jets stay told apart where they cross. Every jet's light runs from a deep shade of its colour at the edges to near white at its hottest root. Where the colours come from is the `EMBER_COLOURS` setting:

| Value | Colours |
|---|---|
| `cover` (the default) | The playing track's cover, then rox's theme, then Ember's own |
| `palette` | rox's theme alone, then Ember's own |
| `own` | Ember's own: red and orange for the bass through yellow, green and blue to violet for the highs |

From a cover, Ember takes its dominant colours, orders them round the colour wheel and lays them along the spectrum, so the jets wear the cover's palette. A grey or near-black cover has too little colour to take and leaves the jets in Ember's own. A cover of one colour fans out a little either side of it, so the jets still differ. A new cover eases in over a second.

## Modes

The `EMBER_MODE` setting picks the scene:

| Value | Scene |
|---|---|
| `jets` (the default) | Jets out of a dark sphere in every direction, seen from a slow tumble |
| `row` | A curved row of jets along the bottom, bass on the left to highs on the right, each throwing its band's gas upward, seen from the front |

## Previewing it without rox

The preview runs Ember in a window of its own, driven by an audio file it plays and analyses itself, or by a built-in synthetic piece when no file is given. Run it inside `nix develop`, or anywhere the requirements above are met:

```sh
cargo run --release --features preview --bin roxr-ember-preview -- [FILE]
```

It reads MP3, FLAC, WAV, Ogg Vorbis and AAC in MP4, and themes itself from the file's embedded cover. Drag to turn the camera, Space pauses the audio, R resets the gas and Escape quits.

| Option | Does |
|---|---|
| `--mute` | Plays silence |
| `--no-audio-device` | Runs on a clock of its own, for a machine with no sound output |
| `--cover IMAGE` | Themes from a JPEG or PNG instead of the file's cover |
| `--no-cover` | Draws as if the track had no cover |
| `--palette ACCENT,HIGHLIGHT` | Stands in for rox's theme with these two colours, as `#rrggbb` |
| `--colours cover\|palette\|own` | Where colours come from, as `EMBER_COLOURS` |
| `--mode jets\|row` | The scene, as `EMBER_MODE` |
| `--no-beat` | Leaves Ember's own beat out, so flares come from the onset alone |

To render a track to images and make a video of it, with no window or sound card:

```sh
cargo run --release --features preview --bin roxr-ember-preview -- track.flac --frames 1800 --every 2 --size 1280x720 --start 60 --out frames
ffmpeg -framerate 30 -i frames/frame-%05d.ppm -c:v libx264 -pix_fmt yuv420p track.mp4
```

`--frames` counts 60 Hz steps from `--start` seconds, and `--every 2` keeps every second one, so this is 30 seconds of video at 30 frames a second. The images are PPM, numbered from `frame-00001.ppm`. `--size` runs from 16x16 to 3840x2160 and defaults to 1280x720. A file's render stops three seconds after the track ends.

Given a file and `--bursts` instead, the preview draws nothing and counts the flares the track throws, with rox's onset alone and with Ember's beat added, and how far each band swings in a typical second.

## Environment variables

Under rox, Ember reads these from rox's environment.

| Variable | Does |
|---|---|
| `EMBER_COLOURS=cover\|palette\|own` | Where the jets' colours come from, as under Colours |
| `EMBER_MODE=jets\|row` | The scene, as under Modes |
| `EMBER_NO_TEXTURE=1` | Draws into rox's shared memory even when rox lends a GPU texture |
| `EMBER_FREEZE=<seconds>` | Holds the scene still from that many seconds on. With nothing playing and ten seconds or more, the frame is usually the same on every run, so the two ways of drawing can be compared pixel for pixel. Sooner, it still holds gas coloured while rox's theme eased in, which lands at a slightly different moment each run |
| `WGPU_BACKEND`, `WGPU_ADAPTER_NAME` | wgpu's own: the graphics API (`vulkan`, `metal`, `dx12`) and part of the GPU's name. They apply whenever Ember isn't drawing into rox's texture. The preview window reads only `WGPU_BACKEND` |

Every ten seconds Ember writes a line to rox's log with its frame rate, its GPU timings, which way the frames went and the range each signal covered.

## How it works

The gas is a fluid simulation on a 3D grid around the sphere, stepped on the GPU on Ember's own 60 Hz clock: the jets push it out, curl noise and vorticity confinement fold it, and nothing pulls it any one way. Four million particles ride the gas, laid in order along a few lines across each jet's root, so the flow draws them out into thin sheets that fold and roll. Each frame adds up how densely they lie on every pixel, and that density is what glows: bright where a sheet folds or is seen edge on, faint where it's seen face on. The grid is ray-marched beneath them as a thin haze, and a blurred copy of the density fills the gaps with a soft veil. rox lends Ember a block of shared memory for frames and, on Linux, a GPU texture. When the texture can be used, the draw's last pass writes straight into it and rox shows it with no copy through the CPU. Otherwise Ember reads each frame back from the GPU into the shared memory. The protocol is rox's renderer guide, `docs/03-implementation/11-renderers.md` in the rox repository. Ember implements it on its own and uses none of rox's code. Its own code opens no files and no network connections.
