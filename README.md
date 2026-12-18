# roxr-ember

Pyroclastic horizons for your music. Ember is a renderer for [rox](https://github.com/zealsprince/rox), the desktop music player. It simulates glowing gas on the GPU, moves it with the playing track's spectrum and beat, and colours it from the track's cover or rox's theme, in fourteen scenes it moves between as the music changes.

<p>
  <img src="previews/rings.webp" width="100%" alt="Rings">
</p>
<p>
  <img src="previews/jets.webp" width="32%" alt="Jets">
  <img src="previews/reef.webp" width="32%" alt="Reef">
  <img src="previews/ink-light.webp" width="32%" alt="Ink on a light theme">
</p>
<p>
  <img src="previews/fission.webp" width="32%" alt="Fission">
  <img src="previews/storm.webp" width="32%" alt="Storm">
  <img src="previews/mandala.webp" width="32%" alt="Mandala">
</p>

## Requirements

Linux on x86-64, macOS on Apple silicon or Windows on x86-64, and a GPU whose driver can bind `R16Float` 3D textures for storage, through Vulkan on Linux, Metal on macOS or Direct3D 12 on Windows. Linux builds need glibc 2.35 or later and the Vulkan loader, `libvulkan.so.1`. On NixOS, build from source.

The Detail setting on Ember's target sets how fine the simulation's grid is: 160 cells a side at High, 128 at Medium and 96 at Low. Auto takes High on a discrete graphics card, Medium on Apple silicon and Low on anything else.

## Installing it into rox

Download `zealsprince-ember.roxr` from a release. In rox, open Settings > Renderers, press Install and pick the file, or drop it on rox's window. Switch Ember on from its card, then add a Renderer panel or a Canvas render target that uses it.

## Building

Needs Nix with flakes, or Rust 1.90 or later and the Vulkan loader.

```sh
nix build
```

`result/share/zealsprince-ember/` is the folder rox installs. Copy it into the folder Reveal Folder opens on rox's Renderers page, and make the copy writable so rox can replace it later:

```sh
cp -r result/share/zealsprince-ember <renderers folder>/ && chmod -R u+w <renderers folder>/zealsprince-ember
```

## Building the package

```sh
scripts/package.sh
scripts/check-with-rox.sh <rox binary> [package]
```

The first packs `dist/zealsprince-ember.roxr` for this machine, with `dist/SHA256SUMS`. The second checks a package the way rox reads it on install.

## Releasing

`version` in `Cargo.toml` and `renderer.json` must agree. Push a tag of `v` and that version, and the Release workflow builds every platform and publishes the package:

```sh
git tag v0.1.0
git push origin v0.1.0
```

## The pointer

- Hover lights the gas under the pointer, and moving it pushes the gas along.
- Middle or right drag turns the camera. On a Renderer panel, use the middle button.
- Scroll moves the camera in and out. A middle or right click puts it back.

Developer tools are in [docs/development.md](docs/development.md).

## Licence

MIT or Apache-2.0, at your option. See `LICENSE-MIT` and `LICENSE-APACHE`.
