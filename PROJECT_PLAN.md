# Live Animator: project plan

Agreed 30 December 2026. This plan covers the prototype in detail and everything after it in outline.

Background research is in [docs/research/animation-app-technology.md](docs/research/animation-app-technology.md). Where the two disagree, this plan wins. Words like *cel*, *item* and *clip* are defined in [GLOSSARY.md](GLOSSARY.md).

## 1. What we're building

**A video editor with a full animation studio inside it**, so an animator can finish a whole project without moving to a second program.

What sets it apart:

- Video, audio and animation share one timeline.
- Audio is treated properly, not attached to keyframes the way Flash does it.
- It exports SWF, which still plays through Ruffle.
- Later: live keyframing, physics, and more in section 7.

**What Flash got right, and we keep:** drawing where shapes merge and cut each other, symbols with their own timelines, frame-by-frame and tweens side by side, and being quick to pick up.

**What Flash got wrong, and we fix:** crashes and lost work, poor audio and video, fragile shape tweens, clumsy tools nobody used, no real 3D, the price, and the confusing split between symbol types.

### Success

| Stage | It has succeeded when |
|---|---|
| Prototype | You can import a video, animate over it, add music and a voice track, and export it for YouTube |
| Version 1 | An animator friend finishes and publishes a short cartoon made entirely in it |

## 2. Ground rules

- **Claude writes the code.** You direct it, try each milestone and decide what changes.
- **Quick and dirty, except in two places.** The interface may be thrown away. The engine and the project file format must stay clean enough to build on.
- **The repo stays private** while you decide how the app makes money.
- **Every library must allow a paid, closed-source app.** MIT, Apache, BSD, zlib and similar are fine. MPL is fine if we publish changes to those files. No GPL. FFmpeg only as a separate LGPL library, and only if we need it.
- **Borrowed code is credited** in `THIRD_PARTY.md`, with its license and the exact version used.
- **We don't use other companies' product names** in our name, feature names or marketing, beyond factual statements such as "opens `.fla` files".
- **Work happens on the `rust-prototype` branch.** The Electron app stays on `main`.

None of this is legal advice. Talk to a lawyer before selling anything (section 9).

## 3. How it works for the user

### The timeline

A project has one **main timeline**, built on its frame rate, which plays from start to finish. You can draw, edit video and add audio straight onto it.

**Scenes** are reusable pieces with timelines of their own. They drop onto the main timeline like video clips, and can hold other scenes. A scene can be a whole shot, a character or a blinking eye, so it does the job of both scenes and symbols in Flash. Music and narration sit on the main timeline and run across as many scenes as you like.

| What's on it | How it looks and behaves |
|---|---|
| **Cel** | Always shown frame by frame, at every zoom level |
| **Frame group** | Shows as one clip when zoomed out and moves as one. Its cels appear as you zoom in. It holds only cels, on one layer. If you group anything else, the app offers to make a scene |
| **Scene** | Shown as a clip. Kept in the library, and editing it changes every instance. It loops when stretched past its length, with the loop point marked. Double-click to edit it in place with everything around it faded, or open it in its own timeline |
| **Video clip** | Always shown as a clip. Can be split, or broken into frames: cels you can draw on |
| **Sound** | Always shown as a clip, with its waveform. Can be split at any frame, or between frames |
| **Image** | A clip that lasts as long as you stretch it |

Rules:

- **Any layer can hold anything**, but plays one item at a time, except during a transition. Music and a drawing at the same moment need two layers.
- **Layers can be hidden**, which turns off both their picture and their audio.
- **Transitions** join neighboring items of any kind, including scenes, by overlapping them.
- **A video's audio arrives as sounds on their own layer or layers**, linked to the picture. While linked, they move and split together. Unlink them and each edits like any other clip.
- **Any items on different layers can be linked** so they move together. Linking cels turns them into a frame group. If a link includes cels, it moves in whole frames, and off-grid clips keep their offset.
- **Drawings always sit on frames.** Clips can go off-grid.
- **Snapping** pulls to frames, the playhead and the edges of other items, including off-grid ones. Hold a key to ignore it.
- **Dragging an edge:** on cels, holds the last drawing longer. On clips, trims. A separate stretch tool changes speed.
- **Dropping one item on another overwrites what's under it.** Holding a key inserts it instead, moving later items along.
- **Effects go on an item or a whole layer.** An effect that doesn't apply does nothing.
- **When a video's frame rate differs from the project's**, the app offers to convert the video or the project.
- **Changing the project's frame rate keeps everything at the same moment.** Cels move to the nearest new frame.

### The window

Tools on the left, stage in the middle, properties and media on the right, timeline along the bottom. It has dark and light modes and resizable panels. Panels you can rearrange freely, as in ModuNote and Photoshop, come later.

The stage can fill the whole screen. When a scene is too heavy to play smoothly, a **preview** makes a quick, lower-quality render of it to watch.

### Export

| Format | Prototype | Notes |
|---|---|---|
| MP4 | Yes | H.264 and AAC, for YouTube |
| SWF | Yes | Drawings, scenes, motion tweens and audio |
| PNG, JPG | Yes | The current picture |
| GIF, MOV | Next | MOV and QuickTime are the same format |

**Hidden layers.** An export setting decides whether they're included. They're left out by default.

**SWF and video.** SWF only supports very old video formats. The app offers to turn video into picture frames during export, and warns that the timing may be off if the frame rates don't line up. Effects SWF can't do are baked into pictures, and audio effects are baked into the soundtrack. All of this happens in the export only. **The project is never changed.**

## 4. How it's built

### Libraries

| Job | Choice | Status |
|---|---|---|
| Interface | egui | Works on your Mac |
| GPU | wgpu | Works on your Mac |
| Vector drawing | Vello (compute version) | Fastest tested. Its developers call it experimental |
| Flash-style drawing | AniCraft's geometry code | Free to reuse. Works in our own project ([M0](docs/research/m0-results.md)) |
| Video and audio files | FilmCraft's decoding code, from the same team | Uses the system's hardware decoder, with a pure Rust fallback. Passed M0 on generated files |
| `.fla` files | AniCraft's readers, from the same team | Works on their 19 test files, one real file from Flash 8 and two of yours from CS4. We keep our own copy of the part that reads Flash 8 to CS4, because theirs couldn't read CS4 |
| Audio effects | FilmCraft's `audio-dsp`, instead of the one in craft-libs | Works. It came along with FilmCraft's decoding code |
| Audio output | cpal | Works on your Mac |
| Text for titles | parley and skrifa | Works on your Mac. Emoji don't show yet |
| Pen pressure | craft-libs `tablet` | Built in. Not yet tried with a real tablet |
| MP4 writing | FilmCraft's exporting code and craft-libs | Works on your Mac, with its hardware encoder. Falls back to a pure Rust one |
| SWF writing | Ruffle's `swf` | Works. Output matched in Ruffle |
| Project file | SQLite | Works |

craft-libs is young and changes daily, so we lock it to one exact version and update on purpose.

### Parts

| Part | Job | Must never |
|---|---|---|
| `engine` | The document, timeline, undo, commands, settings | Know about windows or the GPU |
| `render` | Turns a moment in time into a picture | Change the document |
| `media` | Reads video and audio, plays audio | Know about the interface |
| `export` | MP4, SWF, PNG, JPG | Change the document |
| `app` | The window, panels and tools | Hold any project data of its own |

### The rules that matter

1. **One question drives everything:** what does the project look like and sound like at time T? The stage, playback and every export use the same answer.
2. **Time is a whole number**, never decimal seconds. We use 254,016,000,000 ticks per second, as craft-libs does. It divides evenly into every common frame rate and audio rate. Cels are also locked to whole frames.
3. **Audio keeps the time.** During playback the picture follows the audio, and drops a frame if it falls behind. It never depends on the window redrawing, because the system stops that when the window is covered.
4. **Every change is a named command.** Undo, shortcuts, menus and later scripting all use the same list. One drag is one undo step.
5. **Undo keeps snapshots that share unchanged parts**, not full copies.
6. **Decoded video has a fixed memory budget.** FilmCraft once used 12 GB on twelve clips by skipping this.
7. **Work is never lost.** The app autosaves constantly and offers recovery after a crash.

### The document

```
Project
├─ frame rate, stage size, palette, settings
├─ library
│  ├─ scenes, each with a timeline
│  └─ media
└─ main timeline
   └─ layers, each with effects, and able to be hidden or frozen
      └─ items, each with a start, a length, effects and an optional link
         ├─ cel:         a drawing held for N frames
         ├─ frame group: cels that move together
         ├─ instance:    which scene it shows
         └─ clip:        which media it plays, and where to start in it
```

Scene timelines have the same layers and items as the main timeline. A scene can't contain itself, directly or through another scene.

Media files are referred to, not copied into the project file.

**Settings** follow ModuNote's design: each is declared once in a single list, the settings screen is built from that list, and a project's value overrides yours, which overrides the default.

### Designed in now, built later

| Later idea | What the prototype does about it |
|---|---|
| Colors that update everywhere | A shape colored with a locked swatch stores which swatch, not just the color |
| Pixel brushes, pixel animation, image editing | A drawing is either vector or pixel. Only vector tools ship |
| Post-processing, chroma key | Every item and layer passes through a chain of GPU effects |
| Freezing | Any layer, or part of one, can be rendered on its own and stored |
| Particles, physics | Simulations can be saved as frames, so scrubbing and exports always match |
| Plugins, community brushes and effects | Tools, effects and commands live in registries that add-ons can join |
| 3D | Positions can gain depth without breaking old files |
| All of these | The project file carries a version number and upgrades older files |

## 5. Prototype milestones

Each ends with something you can try. **We stop and talk if a pass mark fails.**

### M0. Prove the risky parts

Throwaway tests, before anything is built on them.

- [x] Play a 1080p video with sound for five minutes (generated file)
- [ ] Play a real phone or camera video
- [x] Jump around inside it
- [x] Draw vector shapes over it with Vello, including a mask and a blur
- [x] Pull AniCraft's geometry code into our own project

**Pass:** 1080p plays at full speed, audio and picture stay within one frame of each other, and jumping feels immediate.

**Result:** passed, except that a real camera file is still to be tried. See [M0 results](docs/research/m0-results.md).

**If it fails:** use the system's own video decoders, or FFmpeg as an LGPL library. If Vello can't do masks or effects, use Vello GPU, which is slower but did draw masks correctly.

### M1. Window, timeline and saving

- [x] The window layout, in dark and light
- [x] Layers and cels: add, move, resize, delete, group and ungroup
- [x] Hide layers
- [x] Playback, scrubbing and full screen
- [x] Commands, undo, settings
- [x] Save, open, autosave and crash recovery

**Pass:** force-quitting the app loses no more than a few seconds of work. Passed: the whole app, killed while drawing, got back all but the last half second.

### M2. Drawing and animation

- [x] Select, brush, eraser, line, rectangle, oval, paint bucket
- [x] Shapes that merge and cut, with swatches and locked swatches. Merging runs in the background, only with the shapes a stroke touches
- [x] Dragging points: they snap and join to other points and lines, and curves that line up become one
- [ ] Pressure from Wacom and Huion tablets. Built, but not yet tried with a real tablet
- [x] Onion skin
- [x] Scenes: make one from a selection, place it, loop it, nest it, and open it in place or in its own timeline
- [x] Motion tweens, on drawings, frame groups, scenes, videos and images. Right-click to make one

**Pass:** you can animate a bouncing ball and a simple walk cycle, and it feels good to draw with. This is also where we judge egui.

**So far:** automatic tests made both animations using only the mouse and keyboard. On a drawing with 1,900 shapes, each pen movement took about 2 ms. How it feels to draw with is for a person to say.

### M3. Video and audio

- [x] Import video, audio and images
- [x] Split, trim, move, stretch, overwrite and insert
- [x] Off-grid clips, with snapping to frames and other items
- [x] Linking and unlinking any items
- [x] Breaking video into frames
- [x] Waveforms, volume curves, audio while scrubbing
- [ ] Voice recording. Built, but not yet tried with a real microphone
- [x] The offer to convert mismatched frame rates

**Pass:** you can cut together a two-minute video with music and a voice track.

**So far:** an automatic test cuts a two-minute video from a five-minute one, with music that dips under four voice takes. It played the first 35 seconds through real speakers: 1,049 frames, all of them on time and correct, and no gaps in the sound. Jumping to another place takes about 70 ms, and 116 ms at worst. The videos were made for testing, so real phone and camera videos are still to be tried. How it feels to edit with is for a person to say.

### M4. Effects and titles

- [x] On items and layers: position, scale, rotation, opacity, blur, basic color. They go on the whole picture too, and their values can have keyframes
- [x] A few post-processing effects, such as glow, grain and vignette
- [x] Audio: volume, pan, fades, EQ, compressor, reverb
- [x] Basic text for titles
- [x] Transitions between any two items, starting with a crossfade

**Pass:** effects play back in real time on a 1080p project.

**So far:** passed on your Mac, with a made-up 1080p video at 30 fps. It had crossfades, a title, and effects on every item, layer and the whole picture. In 24 seconds with sound, 717 frames showed, 2 were skipped, none waited for video, and the sound had no gaps. The heaviest crossfade tested took the graphics card about 12 ms of the 33 ms each frame has. 4K hasn't been tried.

### M5. Export

- [x] MP4
- [x] SWF, with its warnings and picture-frame option
- [x] PNG and JPG of the current picture
- [x] The setting for hidden layers
- [x] Quick previews of a scene or project

**Pass:** the MP4 uploads to YouTube, the SWF matches the stage in Ruffle, and you complete the full demo from section 1.

**So far:** the SWF part passed. How the sample film was made is in [The Moon Slipped](docs/the-moon-slipped.md). On 12 frames from each of the five sample projects, fewer than 1 pixel in 2,000 clearly differed between Ruffle and the stage. MP4s open in Apple's own player at the right length, and tests read them back to check that every frame is right and the sound is within 4 ms. A 28-second animated film in 1080p takes about 4 seconds to export, and is 1.3 MB as an SWF. Still for you to do: upload an MP4 to YouTube, and finish the demo with a voice track from a real microphone. In Ruffle the sound runs about 24 ms late, too little to notice. No export has been tried on Windows or Linux.

### M6. Friends try it

- [ ] A Windows build that works properly
- [ ] Wacom and Huion tested on Windows (Huion done, pressure included; Wacom still to do)
- [ ] A few animators make something short, and we collect what annoyed them

**So far:** the app runs on a real Windows PC, and a Huion tablet works there with pen pressure. GitHub builds it on a real Windows machine whenever this branch is pushed, packs a folder for testers with the app, three samples, a guide and a feedback form, and then runs the tests. The first run found that saving failed on Windows. These have been fixed, and saving has worked there since. The tests that draw crashed there, because GitHub's computers have no graphics card and the software Windows uses instead can't cope with the drawing library. The tests now bring a newer version of that software from Microsoft. A tester's computer without a working graphics driver could crash the same way; the log says which graphics it found.

Fixed so far:

- **Saving on Windows.** Windows refused the way a finished file was written to disk.
- **Clicking a cel you've just drawn.** On a slow computer, a click or drag on a new cel could be lost if it came before its stroke had finished merging. GitHub's tests found it.
- **Crash recovery.** A crash during the very first autosave could leave a recovery file with nothing in it. Each autosave now goes in whole or not at all, and waits for the disk far less.
- **Pens on Windows.** Strokes made with a pen would never have been saved. A test now sends what Windows sends.
- **Dropped files** land where the mouse is.
- **Shared projects.** Sounds and videos are found again when a project's folder moves to another computer, as long as they moved with it.
- **Crashes are written down.** Help > Show Log File finds a text file that a tester can send back.
- **Long strokes.** A stroke fell further behind the pointer the longer it went on, because its finished outline was worked out again after every movement. It's now shown in simple pieces until the pen is lifted. On the Mac, each movement took 32 milliseconds after 20 seconds of drawing, and now takes under 2.
- **Long films.** Tried with two hours cut into 1,800 and 3,600 clips on the Mac. Moving everything after a cut took 4.4 seconds and now takes under 3 milliseconds. Big projects no longer lose clips to the Mac's limit on open files, and Fit Timeline shows the whole film.

- **Autosave on slow disks.** Autosave waited for the disk to confirm every write, so on a slow one it fell behind, and a crash could lose about 2 seconds of work. It now writes every half second and only waits every 5 seconds. With an imitation disk that takes 0.2 seconds to confirm anything, a crash of the app loses less than half a second. A power cut can lose about 5.
- **Pen buttons on Windows.** The button on a pen's side was ignored whenever Windows Ink was on. It now right-clicks, either on its own or held while tapping. Still to try on a real tablet.
- **Stretch** only worked on videos and sounds. It now works on everything: scenes play faster or slower, and drawings, groups and keyframes spread out to fit.
- **Playing inside a scene.** Everything around a scene opened in place stood still while it played. It now keeps going, however deep the scene is.
- **Onion skin** now shows scenes, and anything with a tween.
- **Double-clicking the timeline** adds a keyframe: a new cel on an empty frame, a copy of a held drawing, or a keyframe on a tween.

**Opening `.fla` files** came forward from after the prototype, because you have some to try. A `.fla` or `.xfl` opens from File > Open or by dropping it on the window. It becomes a new, unsaved project, and the original isn't touched. Drawings, symbols, tweens, text, pictures and sounds come over, and a list says what's different. Files from Flash 8 and later work. CS4 was added using two of your own files, which AniCraft's reader refused: all six screens of Sprites match its SWF, apart from gradients. CS3 sits between the two and should work, but we have no file to try. In 15 of the test files, everything is in the right place on every frame.

Not brought over yet, because we don't have them ourselves: gradients and picture fills (they become one color), masks (hidden, so what they covered shows), tints and other color changes on symbols, blend modes, shadows, glows and bevels, dashed lines, and the camera. Shape tweens become a drawing for each frame. Scripts are left out, apart from a `stop()` on the first or last frame of a symbol.

**Still to do for long films:** closing gaps, and memory. Each undo step keeps a copy of the whole layer it changed, about 0.4 MB with 1,800 clips on it, and exporting holds on to more with every clip it passes.

**Decide here:** keep egui or replace it, and what version 1 needs.

### If it gets too big

Cut in this order: post-processing effects, voice recording, inserting, the paint bucket's finer options. **Never cut** drawing over video, audio sync, saving or MP4 export.

## 6. Testing

- **Picture tests:** draw known frames and compare them with saved images.
- **SWF tests:** play each export in Ruffle and compare it with our own drawing. This already worked in an early test, with differences only along shape edges.
- **Sync test:** a video with a flash and a beep, to measure drift.
- **File tests:** save, reopen and compare. Every older file version must still open.
- **Builds for all three systems.** Automatic builds on GitHub can cost money for private repos, so we'll agree on that before turning them on.

## 7. After the prototype

| Order | What |
|---|---|
| 1 | Freezing, the rest of `.fla` import (gradients, masks, color changes, blend modes, shadows and glows), shape tweens, pen tool, GIF and MOV |
| 2 | Live keyframing: record an object's movement while the timeline plays. Lip sync |
| 3 | A full bone system with inverse kinematics, described below |
| 4 | Physics, saved as keyframes you can edit |
| 5 | Infographic tools |
| 6 | Scripting ("neo ActionScript") |
| 7 | 3D models, and streaming Blender in as a layer |

**The bone system.** Moho's is the one to match:

- Drawing a chain of bones over a character, with each bone's parent and strength changeable
- Attaching whole layers, single points or a soft area around each bone, and bending pictures as well as drawings
- Inverse kinematics (IK): pull a hand or foot and the rest of the limb follows. It can be turned off per bone, to turn each one by hand
- Targets that hold a hand or foot in place while the body moves, and pinning
- Limits on how far a joint turns, so a knee can't bend backwards
- Bones that stretch and squash, copy another bone's movement, or swing by themselves as the character moves
- Smart bones: turning one bone plays a set of changes, to fix a bent elbow or turn a head
- Several sets of bones for one character, such as front and side views, and saved poses

**Not yet placed in that order:**

- Pixel brushes, pixel animation and basic image editing
- Importing brushes made for other programs: `.abr` (Photoshop), and others such as `.sut` (Clip Studio Paint), `.brushset` (Procreate) and `.kpp` (Krita). Most of these are pixel brushes, so those have to come first
- Opening `.fla` files from before Flash 8: MX 2004, MX and Flash 5. The outside of the file is the same as Flash 8's, but what's inside is laid out differently in each version, and none of it is officially documented. We have eight small files from MX to test with, each with the finished SWF to compare against, and none from MX 2004 or Flash 5
- Importing timelines from other video editors: `.xml` (Premiere Pro, DaVinci Resolve, Final Cut Pro), and others such as `.fcpxml`, `.edl` and `.otio`
- Chroma key and a full post-processing system
- Particles
- Premade effect generators
- Automatic line boil, so a held drawing keeps the slight wobble of one that's redrawn every few frames. Moho's is the one to match: it's part of the brush, a number sets how many frames pass between changes, and 0 makes lines boil only while the drawing moves. Moho needs a brush for it, and ours should work on plain lines too
- A pivot point for transforms, which can be moved
- A 2D camera that moves, zooms and turns, so scenes don't have to be moved around instead. It would also bring over the camera in `.fla` files
- Changing the drawings on several frames at the same time
- Turning shapes and textures into brushes
- Finding everything that already has the same color and tying it to a locked swatch, like the one you've seen in Moho
- Tracking an object in a video, and making something follow it
- Painting over a few frames of a video and having the look carried across the rest, as EbSynth does. Check the license before using any of its code
- Having more than one project open at a time
- A visual overhaul
- Drop shadow and inner shade effects
- Line styles that people can customize
- Community assets, effects, brushes and plugins
- A better onion skin, with help for in-betweens. Ideas to take from Callipeg:
  - Placing the onion skin pictures between two drawings, as a guide to draw over. One point on each sets where it goes, and two also set its size and angle
  - Following an arc, and snapping the spacing to halves, thirds or quarters
  - Moving a drawing in the onion skin without moving the real one, and choosing the onion skin's colors and strength
- Showing whether playback is running in real time or falling behind
- Icons for the tools and buttons, which only have names now, and for the app itself
- Rearrangeable panels and appearance settings
- A "collect everything" option for sharing projects
- Matching the project's frame rate to a track's tempo (BPM), so every beat lands on a whole frame. At 24 fps a 175 BPM beat lasts 8.23 frames; at 23⅓ fps it lasts exactly 8

We'll place these after M6, using what your friends ask for.

## 8. Risks

| Risk | What we do about it |
|---|---|
| **It's two big apps in one** | Keep both halves basic until M6. Use the cut list |
| **Real camera files may behave differently** | Generated files passed M0 and M3, including sideways phone-style ones with uneven timing. Still to try: real ones, with a pure Rust decoder and FFmpeg as fallbacks |
| **craft-libs or Vello changes or breaks** | Lock versions, and keep each behind our own small interface |
| **AniCraft's team also makes FilmCraft, a video editor** | They could combine the two. Our answer is one timeline and better audio, tested early with real animators |
| **egui feels limiting** | The interface holds no project data, so it can be replaced |
| **Quick code becomes permanent** | Review what to keep and what to rewrite after M6 |

## 9. Decide later

- How it makes money, and whether any of it becomes open source
- The final name, with a trademark search first
- **H.264 licensing.** A video encoder being free code doesn't include the patent rights. Using the encoders built into macOS and Windows may help. Ask a lawyer before release
- How community content is shared, and whether creators can sell it

## 10. Decision log

| Decision | Why |
|---|---|
| Native Rust, not Electron or Tauri | Fastest option, with no boundary to pass video frames across |
| Start fresh instead of extending AniCraft | A video editor at heart, not a Flash copy |
| Video and animation share the same timeline | Nobody has to learn two, and drawing over video needs no special mode |
| Any layer holds anything | Creative freedom. A mismatched effect simply does nothing |
| Loose cels always show frame by frame | What you see matches what the thing is. Grouping is how you opt in to clips |
| Scenes replace Flash's symbols and its scenes | They were the same idea twice: a timeline you can place. Flash also split symbols into three types, which confused people |
| A tween never turns a drawing into a scene | Making a scene is a choice of its own. A tweened drawing can still be drawn on |
| Vello over Vello GPU | About 3.7 times faster at 1,000 moving shapes, and 6 times at 10,000 |
| A crossfade reaches the same way into both items | Neither has to move, and it works on any two that touch. One without enough footage holds its last picture |
| A title keeps its letters as shapes | It looks the same on a computer without the font |
| A preview plays on the stage, and any change ends it | It never shows something that's no longer true, and there's no separate window to manage |
| An SWF bakes only the parts that need it | Everything else stays as drawings, which are smaller and sharp at any size |
| Testers send a log file themselves | The app never sends anything on its own |
| Freezing waits until after the prototype | Quick previews cover heavy scenes until then |
