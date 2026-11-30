# roxr-ember

Ember is a renderer for [rox](https://github.com/zealsprince/rox), a desktop music player. A renderer is a separate program that rox runs to draw a render target, a picture on one of rox's Canvas panels, in time with the music. Ember's picture is a hole in space throwing jets of glowing gas out in every direction, the gas behind it bent round its rim. The jets make a spectrum around it: the bass jets on one side, the highs on the other, each following its own part of the music's spectrum and as long and bright as that part is loud, breaking into curls and ribbons as they go. A kick makes the bass jets flare, and the kit's hats and snares flare the highs. The colours come from the playing track's cover, from rox's theme, or from Ember's own spectrum. It has eight other scenes, listed under Modes, and left to itself it moves from one to the next as the music changes.

## Requirements

- Linux, with a GPU and Vulkan driver that can bind `R16Float` 3D textures for storage. Each render target takes about 480 MB of video memory drawing at 1280x720 and about 740 MB at 3840x2160, and once a scene has drawn with depth of field, about 30 MB more at 1280x720 and 230 MB more at 3840x2160. Once a target has drawn at a size it keeps that much until it stops.
- macOS (Metal) and Windows (Direct3D 12) are untested. Ember has code for both that draws through rox's shared memory, but it has never been built or run on either.
- To build it: Nix with flakes, or Rust 1.90 or later. Without Nix, the binary needs the system's Vulkan loader (`libvulkan.so.1`), and the preview needs `pkg-config` and ALSA's development files. The flake's dev shell has all of these.

## Installing it into rox

A release carries `roxr-ember.roxr`, one package with builds for Linux (x86_64 and aarch64), macOS (Apple silicon and Intel) and Windows (x86_64), and `SHA256SUMS`. The Linux builds need glibc 2.35 or later and the system's Vulkan loader, `libvulkan.so.1`. On NixOS, build the package from source as below.

1. In rox, open Settings > Renderers, press Install and pick `roxr-ember.roxr`, or drop the file on rox's window. Ember lists on the Renderers page, switched off.
2. Give it somewhere to draw. A Renderer panel shows it filling a panel: with design mode on, the Panels menu lists Renderer under Visualizers, and Pick a Renderer offers Ember. Or add a Canvas panel, right-click its empty stage in design mode and pick Add Render Target > Ember.
3. Ember's card comes up. It lists the signals Ember follows, says it gets the theme's colours, the playing track's cover and the music's spectrum, and says whether it runs in rox's sandbox. Switch it on there.
4. On a canvas, rox offers to add the signals below that its pool doesn't have yet. Accept, leave design mode and play something.

To update Ember, install the new `.roxr`. It replaces the old one, and Ember is switched off until you switch it on again on its card.

rox runs an installed package from a copy it unpacks into its data folder, so that folder has to be on a filesystem that lets programs run. On one mounted `noexec` the start fails with "Permission denied".

## Building

With Nix:

```sh
nix build
```

The result is the folder rox installs, `result/share/roxr-ember/`: `renderer.json`, this platform's build at the path it names under `bin/`, and the screenshots under `previews/` that rox shows on Ember's card. The manifest names only the build the folder holds. The binary has the Vulkan loader's folder as its runpath, so it finds the loader on NixOS too. To install it, press Reveal Folder on rox's Renderers page and copy it into the renderers folder that opens. The files from `nix build` are read-only, so make the copy writable for rox to replace it later:

```sh
cp -r result/share/roxr-ember <renderers folder>/ && chmod -R u+w <renderers folder>/roxr-ember
```

## Building the package

```sh
scripts/package.sh
```

This builds `roxr-ember` in release for this machine and packs `dist/roxr-ember.roxr` holding that one build, with `dist/SHA256SUMS` beside it. The same build packs to the same bytes. Run inside `nix develop`, it writes the dev shell's Vulkan loader into the packed binary as its runpath, which only lasts as long as that store path is kept.

To check a package the way rox will read it, given a rox binary:

```sh
scripts/check-with-rox.sh <rox> [package]
```

It refuses a package whose manifest names a build the package doesn't hold, or holds a build the manifest doesn't name, then runs `rox --check` on it and passes only a sandboxed renderer that loads as a `.roxr`. The package is `dist/roxr-ember.roxr` when none is given.

Both go through `cargo xtask`, the packer in `xtask/`:

| Command | Does |
|---|---|
| `cargo xtask pack [--out DIR] [--complete] [--tag TAG] KEY=BINARY...` | Packs `DIR/roxr-ember.roxr` and `DIR/SHA256SUMS`, `dist` by default, from the builds given by platform key, such as `linux-x86_64=target/release/roxr-ember`. `--complete` refuses to pack without every platform `renderer.json` lists, and `--tag` a tag that isn't `v` and the version |
| `cargo xtask verify FILE [--rox ROX]` | Checks a `.roxr` as above, and with `--rox`, runs that rox's `--check` on it |
| `cargo xtask version [--tag TAG]` | Checks that `Cargo.toml` and `renderer.json` carry the same version, and the tag with them |
| `cargo xtask platform` | Prints this machine's platform key |

## Releasing

The version is `version` in `Cargo.toml` and in `renderer.json`, and the two have to agree: `cargo test` and the release both check. Push a tag of `v` and that version:

```sh
git tag v0.1.0
git push origin v0.1.0
```

The Release workflow builds Ember for `linux-x86_64`, `linux-aarch64`, `macos-aarch64`, `macos-x86_64` and `windows-x86_64`, packs the five into one `roxr-ember.roxr` with `cargo xtask pack --complete`, and creates the tag's GitHub release with `roxr-ember.roxr` and `SHA256SUMS` attached. A tag that isn't `v` and the version fails before anything builds. A platform that fails to build fails the release, and nothing is published.

## Settings

Each render target has its own settings, in the canvas inspector or a Renderer panel's settings, and a change shows on the next frame without starting Ember again:

| Setting | Does |
|---|---|
| Scene | Auto, the default, or one of the scenes under Modes, which holds it. On Auto, Ember picks the scene as the music goes, as under Auto. A change of scene carries the gas over, the camera glides to the new view and the colours ease over a second |
| Colours | Where the colours come from: the cover, the theme, or Ember's own, as under Colours |
| Colour Range | Faithful, the default, or Wide. Faithful keeps the scene to the cover's or the theme's own colours, as much of each as there is and as muted or as dark as they are. Wide spreads their hues vivid across the spectrum, as under Colours |
| Calm to Wild | How hard the music moves the scene, and how loud it has to be to open it, 0 to 100. At 50 it's Ember as designed, opening fully at a mastered track's loudness. Towards Calm a quiet passage sinks, soft hits don't flare and only loud music opens the scene; towards Wild a quiet passage lifts, soft hits flare too and a quiet master opens it, as under What it reacts to |
| Time Follows Music | How much the music holds the scene's clock, 0 to 100, 90 by default. Everything the scene does runs on that clock: the gas's motion, its stirring, its fading and how fast new gas leaves. Held by the music, a hit pushes the clock on and the push eases out over about half a second, so sparse notes step the picture on note by note and a beat pulses it, hits coming thick and fast keep it flowing at the scene's full pace and never past it, and a lull slows it almost to a stop, the gas hanging where it was with its colours. At the default a breakdown of soft pads runs at about a twentieth of the pace, and a plain four on the floor swings it between about half and four fifths on every beat. Paused, it stops outright. At 0 the scene always runs at its own pace, as Ember did before the setting. The camera and the pointer stay on the wall's time, and a drag or a click runs the clock while it touches the gas, so a held picture still answers |
| Trail Length | How long the trails last, 0 to 100. At 50 they last as Ember always drew them; at 0 half as long, at 100 twice. In Row, Circuit and Nebula it's how long a hit's light lasts and how far back through the matter it reaches |
| Beat Pulse | How hard the music pulses through the gas already in flight, 0 to 100. A kick sends a wave of light down every trail, from the roots to the oldest gas, shoving the gas it passes, and the whole volume churns harder in a loud phrase and goes glassy in a lull. At 0 neither |
| Sparks | How many sparks a hit throws, 0 to 100, none at 0: short glints from the jets a kick or a hat flares, scattering out in their jet's colour, curling with the gas and burning out while they still fly |
| Trail Colour | By Note, the default, or By Band. By note, the gas a jet throws takes the colour of the note sounding in its part of the spectrum as it leaves, and keeps it, so a melody draws a trail whose colour changes along its length and a held note a solid stretch. By band, a jet is its own colour all along |
| Emitter Drift | How far each jet's root wanders as it throws, 0 to 100, 20 by default, a slight wander: further on a hit, so the gas doesn't leave from one fixed point. Ribbons, Circuit and Nebula draw from where their heads and walkers are and keep still |
| Camera Drift | Whether the camera moves on its own. Off, it holds where it is and moves only while you turn it, or in Head to follow the head. A change of scene still takes it to the new scene's view |
| Depth of Field | Off, Soft, the default, or Strong. In Head, Ribbons, Circuit and Nebula the camera focuses on what the scene is about, and the particles nearer and further than that soften into discs of light, as under Depth of field. Strong opens the lens further. The other scenes are sharp throughout whatever it says |
| Ground | Follow Theme, the default, or Always Dark. Following a dark theme, the glowing scenes lie on the colour round the target, held dark, so the panel matches the panels beside it. Following a light theme, they print on its colour, as under On a light theme. Always Dark is Ember's own near-black on a dark theme and a charcoal box on a light one, whatever the theme's colours |

Ember draws at the size of its pane or item, and follows it when it's resized, without starting again. The simulation carries on through a resize.

## What it reacts to

Ember's manifest asks rox for the music's spectrum: how loud each frequency is, about 61 times a second. Each jet hears its own slice of it, laid out along the spiral from the bass to the highs. The two lowest jets split everything under 150 Hz as sub and bass, since the spectrum can't tell the low end apart any finer, and the rest share 150 Hz to 16 kHz evenly in pitch. Neighbouring slices overlap a little, so a note moving up the scale passes from one jet to the next. With nine jets:

| Jet | Hears |
|---|---|
| 1 | 20 to 65 Hz |
| 2 | 55 to 150 Hz |
| 3 | 134 to 327 Hz |
| 4 | 261 to 638 Hz |
| 5 | 509 to 1,243 Hz |
| 6 | 991 to 2,422 Hz |
| 7 | 1,931 to 4,720 Hz |
| 8 | 3,762 to 9,196 Hz |
| 9 | 7,331 to 16,000 Hz |

The row's and the vortex's twelve jets split 150 Hz to 16 kHz ten ways instead, as do the circuit's heads and the nebula's walkers, four to a slice, and the nebula's blasts. The ribbons' and the ink's six split it four ways, and the head's eight strands six ways. The two lowest jets follow how much of their slice sounds, so a kick still moves them under a bass note held at the top. The ones above follow the loudest note in their slice, so a melody walks up the sphere. Each jet is read against its own range over the last few seconds as well as its level, so on a loud master a kick still swings the bass jets, and a slice that only catches a faint overtone doesn't flash. That range lifts a jet only as far as the music is loud: how loud it really is, the loudest part of the spectrum on rox's -66 to -12 dB scale, opens the scene. A mastered track's drop opens it fully, its quiet passages less, and a quiet master a little, so a quiet track draws a sparse, soft scene and a drop opens it up. Music that can be heard at all always opens it that little, so a master twenty or thirty dB down never draws an empty picture. Calm to Wild sets how loud is loud enough. Ember also finds beats of its own in the spectrum: a kick in the sub-bass flares the bass jets, and a hit on the kit's top, 4 to 16 kHz, flares the highest jets. A hit, Ember's own or rox's onset, flares only as far as the scene is open, so a soft bed of sound doesn't set it firing.

How much gas the jets throw follows the loudness too. A loud passage throws the whole stream, a quiet band thins to a few wisps and a silent one throws none. Once the music pauses or stops nothing more leaves, and with Time Follows Music at its default the scene's clock stops with it, so the gas already in flight stays exactly where it was, its colours kept, and moves on when the music does. Turned down, a pause lets the gas drift on and dim for a good while and go dark within about a minute. Row, Circuit and Nebula give off matter all the time while the music plays, as under Modes.

Without the spectrum, from a rox that doesn't lend it or with `EMBER_NO_SPECTRUM=1`, the jets follow three bands of rox's signal pool instead, and the log says so in one line.

rox works out signals from the audio as it plays and keeps them in a pool that every render target reads (Application > Signals). Ember draws from whatever the pool holds. It's at its best with these five, which its manifest names so rox can offer them:

| Name | Kind | Band | Drives |
|---|---|---|---|
| Bass | Band | 30 to 120 Hz | The jets on the bass side of the sphere, without the spectrum |
| Mids | Band | 250 Hz to 2 kHz | How fast the gas swirls, and the jets in the middle without the spectrum |
| Highs | Band | 2 to 8 kHz | How hard the gas curls and folds, and the jets on the highs' side without the spectrum |
| Level | Level | | How loud every jet can get |
| Kick | Onset | 30 to 120 Hz | A flare of the bass jets and a kick to the swirl |

Each is offered at Response 30% and Threshold 0%. Ember sorts bands by their lower frequency into low, mid and high, whatever they're named. A Trigger or a Beat works in place of the Onset. An aggregate signal, if the pool has one, sets how fast the jets turn round the sphere. Without one they turn with the seconds of music played.

Without the spectrum each band is read against its own range the same way, with the pool's level saying how loud the music is, and Ember finds its beat in the low band, since on a loud master rox's onset rarely fires. A pool with no level, and no spectrum, says nothing of loudness, and the scene opens as if the music were loud. When rox says the music has stopped, the jets stop throwing over a couple of seconds. A rox too old to say so is taken to have stopped once its lines stop.

## The pointer

Ember answers the pointer while it's over the picture. rox sends it only then, and never to a renderer drawing the window's backdrop, so a scene is complete without it.

| Gesture | Does |
|---|---|
| Hover | The gas under the pointer lights up a little and turns slowly round it |
| Left click | Bursts the gas apart where it lands, with a puff of glow and a spray of sparks in the colour of the nearest band |
| Left drag | Pulls the gas along with the pointer |
| Middle or right drag | Turns the camera. Let go, it eases back to its own motion |
| Scroll | Moves the camera in and out, within limits each scene sets: the wheel turned away from you moves in, a notch about a tenth of the way |
| Middle or right click | Puts the camera back where scroll found it |

On a Renderer panel the right button opens the panel's menu, so there it's the middle button that turns the camera. In Head the camera still follows the head and a drag turns it round the head. In Row and Vortex the view's fit to the pane stays, and scroll moves in and out from it. A sparks setting of 0 leaves a click's sparks out too.

Some scenes take the left button their own way. In Circuit the camera is inside the field: a middle or right drag looks round, scroll narrows or widens the view, a left click throws a star of branches from where it lands and a left drag turns the heads under the pointer to run the way it moves. In Nebula a click sends light out along the strands from the node nearest it, and a drag let go sets a blast off where it's let go, in the loudest band's colour.

## Colours

Each jet takes a colour from its place along the spectrum, and its gas keeps that colour, so jets stay told apart where they cross. Every jet's light runs from a deep shade of its colour at the edges to near white at its hottest root. Where the colours come from is the Colours setting:

| Choice | Value | Colours |
|---|---|---|
| Cover (the default) | `cover` | The playing track's cover, then rox's theme, then Ember's own |
| Theme | `palette` | rox's theme alone, then Ember's own |
| Ember's Own | `own` | Ember's own, which each mode has its own of |

Ember's own colours, from the bass to the highs:

| Mode | Own colours |
|---|---|
| `jets`, `row`, `vortex` | Red and orange through yellow, green and blue to violet |
| `ribbons` | Fire to ice the long way round: orange and red through magenta and violet to blue and azure |
| `rings` | One ring a colour, round the wheel from the south pole to the north: blue, violet, red, the bass's orange at the equator, gold and green |
| `head` | Fire trailing verdigris: orange and gold through green and teal to cyan |
| `circuit` | A lit board: red and amber for the bass, gold and green through the middle, cyan and electric blue for the highs |
| `nebula` | An emission nebula's, a little pale: deep red and rose for the bass, through magenta and violet, to teal and cyan at the top |
| `ink` | Dyes: vermilion and crimson, violet and ultramarine, teal and viridian |

With Trail Colour by note, each jet hears where the loudest note in its slice of the spectrum sits, from the bottom of the slice to the top, and the gas leaving it walks the look from the jet's own colour towards its neighbours', two jets' worth either way, turned a little round the colour wheel on top: a third of a radian either way with Ember's own colours or Wide, a few degrees with Faithful. A note in the middle of a slice is the jet's own colour. The walk stays in whatever the colours come from: Ember's own spectrum, the cover's colours or the theme's.

From a cover, with Colour Range on Faithful, Ember finds the colours the cover is made of and how much of it each covers, its greys too, and lays them along the spectrum in order round the colour wheel, then its greys from dark to light, each taking as much of the spectrum as it takes of the cover. A small vivid accent, a gold ring on a dark sleeve, takes a narrow stretch of its own and never a third of the scene. Each keeps its chroma, lifted a little since a printed colour reads dull as light, and its lightness sets how bright its gas is, so a pastel cover draws a pale scene, a dark and moody one a darker, still glowing one. A cover with little or no colour draws in its own greys, with whatever faint tint they have, from dim smoke at the bass to white at the top, so a black and white sleeve is a monochrome grade and brightness does the work hue did. A cover of one colour varies along the spectrum by lightness and chroma and a little in hue, so its bands still tell apart. A note's walk stays among the cover's own colours, and between two far apart on the wheel it steps from one to the other rather than passing through a hue the cover doesn't have. Where the light of two far apart colours sums on a pixel, a blue band crossing an orange one, the mix would come out a pink or a violet the cover doesn't hold, so it's drawn as the grey it nearly is. The theme's colours are taken the same way, its accent and highlight standing in for a cover's parts.

With Colour Range on Wide, Ember takes the cover's dominant hues, pushes them vivid and gives each an equal stretch of the spectrum. A grey or near-black cover has too little colour to take and leaves the jets in Ember's own, and a cover of one colour fans out a little either side of it. That was Ember's only way before the setting. Either way a new cover eases in over a second.

## On a light theme

rox says whether its theme is dark, and the colour round the target. On a dark theme Ember glows on its own near-black. On a light one, with Ground following the theme, every glowing scene prints on the colour round the target instead, so the panel sits flush in the window: the light the scene would give on the dark becomes pigment, its hue soaking the rest of the spectrum out of the paper and its brightness setting how deeply, so a faint wisp is a pale wash and a bright jet a deep saturated stroke. What burns white on the dark burns to the darkest shade of its own colour, the bloom bleeds into the paper round it, and sparks print as dark streaks. The jets' hole is the ground sunk into the page, its own colour deepened towards its middle and ringed by the pigment its photon ring prints, the rings' orb a smoky glass, the head a drop of ink with its colour round it. A thick stroke keeps getting deeper by less and less, so its strands still show in it rather than flattening to one tone. Grey light has no hue to soak out of the paper, so it prints as grey ink instead, as deep as it's bright. The ink scene already lies on the theme's colour, pale or dark. rox sends the colours once a theme change has eased in, and Ember fades from glowing to print and back over a third of a second beside rox's own fade, without starting again.

On a dark theme the glowing scenes lie on the colour round the target the same way, so a navy window keeps a navy panel, and the panel's edges are that colour exactly: the vignette darkens the light over the ground, never the ground. A ground lighter or more colourful than a deep navy is brought down to one in its own hue, so the gas keeps its blacks.

A scene prints only where there's paper to print on. If rox says the theme is light while the colour round the target is dark, as it can under song theming, the scene glows on that dark colour instead.

## Modes

The Scene setting picks the scene, or Auto, `auto`, the default, for Ember to pick:

| Value | Scene |
|---|---|
| `jets` | Jets out of a hole in every direction, seen from a slow tumble, and where Auto starts |
| `row` | Twelve sources along the floor of the picture, bass on the left to highs on the right, each giving off a column of glowing matter, lit by how hard its band was sounding as it left, seen from the front |
| `vortex` | A whirlpool: the row's bands round its rim, their gas wound in and swallowed down a funnel in the middle, seen looking down its throat |
| `rings` | A dim orb wound in rings of colour, one a band of the spectrum, seen from above its equator |
| `head` | One bright head wandering the volume with a trail behind it, followed by the camera |
| `ribbons` | Six heads, a band each, drawing brush strokes of light across the frame through still air, seen from low over the middle |
| `circuit` | A field of straight tracks turning in 45 degree steps, seen from inside as the camera glides through it |
| `nebula` | A dim web of filaments filling the volume, its strands lit again where their band sounds, and now and then a blast inside it, seen from close in |
| `ink` | Lit plumes of ink blooming slowly and folding through each other, on the theme's own background |

A setting saved with `loom`, `fibres` or `blasts`, scenes Ember had before the nebula took their place, draws the nebula.

In `jets` the sphere is a hole. Light passing it bends, so the gas behind it is seen pushed out round its rim and wrapped into a ring there, and dim arms of gas spiral down its throat. A photon ring circles the rim in the colours of the jets nearest it, brighter on a kick and in a loud passage. The hole draws in the gas between the jets, which spirals round it slowly and vanishes at its skin, and dust drifts in from the edges, twinkling on the highs.

In `row` nothing is drawn but the matter. Each of the twelve bands is a flat source on the floor that gives off matter straight up all the time the music plays, whatever its band does: the column of it is the band's bar, standing as a wall most of the way up the picture before it folds into smoke. The camera sits close in front, the row across the width and its floor along the bottom edge. Each particle is stamped with how hot its band was the moment it left and keeps it, cooling as it climbs, so a hit sends up a hot, bright block in the band's colour, a quiet band a cold dark one, and the column is lit in stacked blocks where the band sounded, its height and brightness reading the spectrum at a glance. A new hit runs its light up the matter already in its column from the bottom in about half a second, the matter it reaches taking the hit's colour and heat and cooling again. Above, the columns break into smoke that folds and hangs over the row. When the music pauses the sources stop with the rest.

In `vortex` the twelve bands sit round the rim of a whirlpool, the bass at the back left and the highs at the back right, so the spectrum reads left to right across the front as the row does. Each throws its gas round the rim and in, a loud band running further round before it winds in. The spin is fastest at the middle, where a drain swallows what reaches it down a funnel, and debris spirals in after it. The camera looks down into the throat at a slant, drifting from side to side.

In `ribbons` each of six heads hears a slice of the spectrum and wanders a wide, shallow stretch of the volume on a path of its own, laying a brush stroke of fine strands behind it, the head the stroke's bright tip. The strands drift towards and away from each other and brighten and dim along the stroke, and the old stroke frays into wisps. A loud band speeds its head; a quiet one's glides slower on the same wide curves, dimmer. A note high in the slice turns the head upward and a low one down, so a melody draws its own shape in the stroke's height, and with Trail Colour by note in its colour along its length. A kick flicks every cord out sideways. A slow wind turns the whole volume, carrying the strokes round in arcs.

In `rings` the same six bands each throw their two ribbons from opposite sides of the orb at one latitude, so each band winds into a ring of its own colour with dark between. The bands take turns north and south of the equator, the bass nearest it and the highs towards the poles. The orb holds the gas at its skin to its spin, so the rings wind round it and spiral out slowly, a loud band further. A kick throws a ring of gas straight out from the equator.

In `head` the head's eight strands each hear a slice of the spectrum, the bass straight back and the highs splayed wider, so the trail's colour follows the music. The level and the bass swell the head and speed it up, eased over seconds, and a kick bursts it open. It never retraces its path.

In `circuit` forty-eight heads, four to a slice of the spectrum, run through the volume laying buses of fine parallel tracks that turn only in steps of 45 degrees, cut by chamfers like a circuit board's. A head runs level until a change of note in its slice: up turns it to climb and down to dive, and the next note levels it again, so a rising melody draws a staircase going up and a falling one a staircase going down, each head of a slice mirroring the next. A head with no note to turn on swings round a right angle every few seconds. Loudness sets a head's speed and its bus's brightness, the newest stretch of each bus burns, a kick sends a pulse back down every track and throws short branches off the loudest heads, and a new section of the music turns the whole lattice a little, so the old tracks lie at an angle to the new. The camera glides through the field looking down on it, which repeats every way so the glide never meets an edge, and the far tracks fade into the dark.

In `nebula` a web of filaments fills the volume: strands that meet at nodes, swelling into bright knots there and thinning out between, near ones large and soft through the lens and far ones fine. Its matter sits cold and dim in the cover's colours, greyed, and lasts most of a minute of the music's clock, laid by forty-eight walkers, four to a slice of the spectrum, that run the web's edges node to node and lay it again as they pass, so the web grows in over the first several seconds of the scene and renews itself without fading out or filling in. A slow stir lets it drift. The bass walkers keep to the lower part of the web and lay thick strands, the highs keep to the upper part and lay fine ones, each in its band's colour, so where a strand is and how thick it is say which band it answers. Matter leaves hot while its band sounds and cools in a few seconds. A hit in a band lights its walkers' strands again from the newest back to the oldest, five seconds of their age a second and reaching back some twelve, so the light travels along the strands node to node: a melody draws moving light through a standing web, and a quiet passage leaves it hanging still and dark. Now and then a strong hit, the drop or a full accent, never a lone note, sets a blast off at a node, one at a time and at least nine seconds apart: a short bright flash, a shell that shoves the strands round it outward so they bow and tear, and runners that race out along the nearest strands laying hot matter that cools as it goes, so the heat runs out through the web. The gap it leaves fills in again as the walkers come round. A hover warms the strands under the pointer a little.

In `ink` six plumes come in from a ring near the edge of a wide volume, the upper ones one way round and the lower ones the other, so they shear past one another and roll. A band's hits let its dye in slowly, so it blooms where it enters, thick and slow to curl, and the dye lasts long enough that the colours of different bands layer up and fold through each other. The ink is lit from the upper left and shadowed by the ink in front of it, and lies on the theme's background, pale or dark, whichever colours it takes. Without a theme it's on a dark slate.

In `circuit` the tracks stay once they're laid, for most of a minute of the music's clock. When the cover changes, the scaffold and the light its hits send take the new cover's colours over a few seconds, as the nebula's web and the row's columns do. Each stretch leaves burning with its band's heat and cools in a couple of seconds to a dim grey scaffold. A hit in a band runs light back along that band's tracks from the newest, ten seconds of their age a second and fading over the last several seconds' worth, the tracks it reaches taking the hit's colour and cooling again, so over time the field is a dark structure and only the tracks of the bands that are sounding light up.

## The backdrop

Drawing rox's backdrop, behind the panels, Ember calms itself: text sits over the picture at partial opacity, and the picture is fitted with Cover, so only its middle is sure to show. The strands are fainter over a fuller veil, nothing burns white, the bloom and a kick's flash are softer, there are no sparks, depth of field is no stronger than Soft, the music moves the scene less, and the camera sits a little further back and moves at half its pace. On Auto each scene stays twice as long, and Circuit and Row, whose fine tracks flicker under text and whose columns stand along the bottom of the frame, aren't picked. The nebula sets no blasts off there, so its web hangs behind the panels lit only by the music. Every setting still applies as it does elsewhere. The ground is left exactly as it is.

Ember knows it draws the backdrop when rox's `hello` says `"host": "backdrop"`. A rox that doesn't say, or says something Ember doesn't know, is taken as a panel, and the picture is drawn as it always was.

## Auto

On Auto, Ember moves to another scene when the music changes: a new track, or a new section of one, which it hears as the bass coming back after a break or as a few seconds that sound unlike what came before them, in loudness or in the spread of the spectrum. A scene stays at least 45 seconds, or 20 when a new track starts, and at most two and a half minutes, so a long piece with no sections still moves on. The change waits for a beat to land on, or lands on the drop that set it off. It goes to a scene that suits how busy and how full the music is, Rings, Ink and Nebula for sparse music and Circuit, Row, Vortex and Jets, the densest, for dense, and never to one of the last two shown. The pick is seeded by the cover's pixels, so a song played again takes a like journey. While the music is paused nothing changes, and it resumes on the scene it left. Picking a scene in the setting holds it, and picking Auto again carries on from the scene that shows.

The gas carries over to the new scene and the camera glides to its view. Into or out of Circuit, where the camera is inside the field, it cuts to dark on the beat and comes up as the new scene lays its first lines. Into Nebula or Circuit, where the camera is close, the old scene's particles fade out over a second and its gas comes back in over a few, so it never fogs the lens.

## Depth of field

In Head, Ribbons, Circuit and Nebula the camera has a lens: Head focuses on the head, Ribbons on the loudest heads, Circuit a short way ahead of the glide and Nebula on the middle of its web, so the near strands soften into wide faint glows and the far ones stay fine. The focus eases after what it follows, and the lens opens a little in a loud passage. Each particle is spread by how far it is from the focus into a soft disc as bright in all as the particle was, so a bright point far behind the focus is a wide, faint round glow, and the gas stays a soft medium round it. On a light theme the discs print as soft washes of pigment.

## Previewing it without rox

The preview runs Ember in a window of its own, driven by an audio file it plays and analyses itself, or by a built-in synthetic piece when no file is given. Run it inside `nix develop`, or anywhere the requirements above are met:

```sh
cargo run --release --features preview --bin roxr-ember-preview -- [FILE]
```

It reads MP3, FLAC, WAV, Ogg Vorbis and AAC in MP4, and themes itself from the file's embedded cover. It works out the signals and the spectrum the way rox's renderer guide says rox does: the same FFT, window, bins and decibel range. The pointer does what it does under rox, Space pauses the audio, R resets the gas, M steps to the next mode and 1 to 9 pick one, each holding it as the Scene setting does, and Escape quits. A change of mode keeps the gas, which fades out on the new mode's terms.

| Option | Does |
|---|---|
| `--mute` | Plays silence |
| `--no-audio-device` | Runs on a clock of its own, for a machine with no sound output |
| `--cover IMAGE` | Themes from a JPEG or PNG instead of the file's cover |
| `--no-cover` | Draws as if the track had no cover |
| `--palette ACCENT,HIGHLIGHT[,BACKGROUND][@SECONDS]` | Stands in for rox's theme with these colours, as `#rrggbb`: dark, or light when the background is, which is also the colour round the target. In a render, with `@SECONDS`, the theme changes to it that many seconds after `--start`. Repeat it for more than one change |
| `--colours cover\|palette\|own` | Where colours come from, as the Colours setting |
| `--mode jets\|row\|vortex\|rings\|head\|ribbons\|circuit\|nebula\|ink` | Holds the scene, as the Scene setting does. Without it the preview is on Auto |
| `--set KEY=VALUE` | A setting as rox sends it, by its key: `mode` as `auto` or a scene, `colours`, `ground` as `theme` or `dark`, `colour_range` as `faithful` or `wide`, `wild`, `music_clock`, `trail_length` and `pulse` from 0 to 100, `trail_colour` as `note` or `band`, `sparks` and `emitter_drift` from 0 to 100, `camera_drift` as `true` or `false`, `depth_of_field` as `off`, `soft` or `strong`. Repeat it for more than one |
| `--no-beat` | Leaves Ember's own beat out, so flares come from the onset alone |
| `--no-spectrum` | Leaves the spectrum out, so the jets follow the three bands as with a rox that doesn't lend it |
| `--reduce peak\|mean` | Has every jet follow its slice's loudest note, or how much of it sounds, instead of the two mixed |

To render a track to images and make a video of it, with no window or sound card:

```sh
cargo run --release --features preview --bin roxr-ember-preview -- track.flac --frames 1800 --every 2 --size 1280x720 --start 60 --out frames
ffmpeg -framerate 30 -i frames/frame-%05d.ppm -c:v libx264 -pix_fmt yuv420p track.mp4
```

`--log-every N` sets how many frames apart its log lines come, each with every jet's energy and note. `--frames` counts 60 Hz steps from `--start` seconds, and `--every 2` keeps every second one, so this is 30 seconds of video at 30 frames a second. The images are PPM, numbered from `frame-00001.ppm`. `--size` runs from 16x16 to 3840x2160 and defaults to 1280x720. A file's render stops three seconds after the track ends.

In a render, `--pointer GESTURE` plays the pointer, timed in seconds from `--start`, and repeats: `hover@S=X,Y`, `click@S=X,Y`, `stir@S=X,Y,X2,Y2,SECONDS` and `orbit@S=X,Y,X2,Y2,SECONDS` for a drag with the left or the middle button, `scroll@S=LINES`, `reset@S` and `leave@S`, with X and Y from 0 to 1 across the picture from its top-left. `--pause FROM-TO` pauses the music for that span of the render, in seconds from `--start`, as pausing it in rox would, and the track picks up where it stopped. It repeats. `--resize WxH@SECONDS` draws at another size from that many seconds after `--start`, as a resized pane would, and `--set KEY=VALUE@SECONDS` changes a setting then. Both repeat, and the images after a resize are the new size.

Given a file and `--sections`, the preview draws nothing either: it says where Auto hears the track's sections, which scene it would change to and when, and the sections the circuit turns on.

Given a file and `--bursts` instead, the preview draws nothing. It runs the track five ways, the three bands with rox's onset alone and with Ember's beat, and the spectrum with each jet reading its slice's mean, its peak and the mix Ember uses. For each it counts the flares and says how far every jet swings in a typical second, how often it sits pinned at the top, how many jets move in a typical second, and how alike neighbouring jets move. `--start` and `--frames` narrow it to a passage. Given `--row SECONDS`, it prints the 128 values of the spectrum's log row it works out at that point of the file, to hold against the row rox writes.

## Environment variables

Under rox, Ember reads these from rox's environment. rox hands a renderer only a fixed list of its variables, so start rox with the ones you set named in `ROX_PLUGIN_ENV`, as in `ROX_PLUGIN_ENV=EMBER_MODE,EMBER_NO_SPECTRUM`.

`EMBER_MODE` and `EMBER_COLOURS` are for development: set, each wins over its setting on every target, and the log says so once.

| Variable | Does |
|---|---|
| `EMBER_COLOURS=cover\|palette\|own` | Where the jets' colours come from, over the Colours setting |
| `EMBER_MODE=jets\|row\|vortex\|rings\|head\|ribbons\|circuit\|nebula\|ink` | The scene, over the Scene setting |
| `EMBER_HOST=panel\|target\|backdrop` | Draws for that host over what rox's `hello` says, for trying the backdrop's calmer look on a rox that doesn't say yet |
| `EMBER_NO_TEXTURE=1` | Draws into rox's shared memory even when rox lends a GPU texture |
| `EMBER_NO_SPECTRUM=1` | Leaves rox's spectrum alone, so the jets follow the three bands, for comparing the two |
| `EMBER_FREEZE=<seconds>` | Holds the scene still from that many seconds on. With nothing playing and ten seconds or more, the frame is usually the same on every run, so the two ways of drawing can be compared pixel for pixel. Sooner, it still holds gas coloured while rox's theme eased in, which lands at a slightly different moment each run |
| `WGPU_BACKEND`, `WGPU_ADAPTER_NAME` | wgpu's own: the graphics API (`vulkan`, `metal`, `dx12`) and part of the GPU's name. They apply whenever Ember isn't drawing into rox's texture. The preview window reads only `WGPU_BACKEND` |

Every ten seconds Ember writes a line to rox's log with its frame rate, its GPU timings, which way the frames went and at what size, the range each signal covered and how far the music opened the scene, the flares, with the spectrum how many writes it read a second, how old they were when read, and each jet's range, and what the pointer sent over the span: moves, each button's presses and releases, and the lines scrolled each way. It also says each new palette rox sends, the stage with it, and once how long the start took to the first frame.

## How it works

The gas is a fluid simulation on a 3D grid around the sphere, stepped on the GPU 60 times a second, each step as far on as the music's clock has run: the jets push it out, curl noise and vorticity confinement fold it, and nothing pulls it any one way. Four million particles ride the gas, each keeping the colour its jet gave it as it left, which with Trail Colour by note is the note of that moment, and the jet itself, in the colour's three lowest bits a half, laid in order along a few lines across each jet's root, so the flow draws them out into thin sheets that fold and roll. The lines never hold one shape: each turns, wanders, breathes in length and bends towards a ring on a clock of its jet's own that runs faster the louder the jet, the note bends them further, and a rise or a hit gathers them into strands and throws them across the jet as well as along it. Ribbons, Circuit and Nebula lay their particles instead as fine lines along the stretch each head or walker moved that step, side by side across its way, so the lines join step to step at any speed. In Circuit those particles never move; in Ribbons they ride the gas, and in Nebula they take up its motion slowly. The nebula's web is a fixed graph of nodes joined to their nearest few by bowed edges, which forty-eight walkers run and sixteen runners race along from a blast or a click; a blast's shell goes into the pressure solve as a source at its centre, which the solve turns into a push through the whole volume. Each frame adds up how densely they lie on every pixel, and that density is what glows: bright where a sheet folds or is seen edge on, faint where it's seen face on. With depth of field each particle's weight is shared between that image and three more by how far out of focus it is, and each of the three is turned to light and spread in soft discs at a fraction of the size before it's added back. Since the particles are light that nothing in front of them hides, the layers add up exactly, with no seam where a sharp strand crosses a blurred one. Sparks are a few hundred more a hit in a buffer of their own, thrown along their jets and curling with the gas, and the scenes with a hole have motes, dust in a third buffer that drifts in and is swallowed. A drain draws the gas into the hole: the pressure solve feeds it from all round, so gas runs in from across the volume. The grid is ray-marched beneath them as a thin haze, and a blurred copy of the density fills the gaps with a soft veil. Each step of the music's clock respawns a fixed slice of the particles, shared among the jets by how loud each is, and as the music quietens less of the slice is thrown and the rest left dead; a held clock respawns nothing, so a particle's place in the ring says its age in the music's time. In Row, Circuit and Nebula the particles carry no heat of their own: each step writes how hot every jet's matter leaves it, and its band's colour, into a row of a small buffer that the particles born that step find by their place in the ring, and each band keeps its last four hits, so the draw works out each particle's heat from its birth, its age and the hits that have reached it, and nothing per particle is stored or written. Each step reads rox's spectrum once, from a block of shared memory rox writes on its own clock, and holds the last write when rox hasn't made a new one. rox lends Ember a block of shared memory for frames and, on Linux, a GPU texture, both at the largest size the target can reach. When the texture can be used, the draw's last pass writes straight into its top-left corner at the target's size and rox shows that corner with no copy through the CPU. Otherwise Ember reads each frame back from the GPU into the shared memory, at the frame's own size. When the target is resized the draw makes its images again at the new size; the simulation's grid and particles don't depend on the size and carry on as they were. The protocol is rox's renderer guide, `docs/03-implementation/11-renderers.md` in the rox repository. Ember implements it on its own and uses none of rox's code. Its own code opens no files and no network connections.

## Licence

MIT or Apache-2.0, at your option. See `LICENSE-MIT` and `LICENSE-APACHE`.
