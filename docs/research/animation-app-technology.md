# Technology for a Flash replacement that also edits video

> **Partly out of date (30 December 2026).** We chose native Rust after this was written, so the Electron, SolidJS, TypeScript and WebCodecs advice no longer applies. Two findings also changed in testing: the compute version of Vello was much faster than Vello GPU, and ordinary Flash-style masks do work in Vello GPU. The current plan is [PROJECT_PLAN.md](../../PROJECT_PLAN.md).

Researched 29 December 2026. Items marked **(measured)** were tested on this Mac (Apple M1 Pro) with the project's own Electron 45.8.2. Items marked **(judgement)** are my conclusions, not something a source states.

## The short answer

Build one engine that can answer "what does the picture look like at time T?", and make everything else a client of it: the stage, video export, SWF export and thumbnails.

1. **Keep Electron and SolidJS for the interface.** Nothing found rules them out, provided pixels never travel between processes.
2. **Move the engine out of the UI.** Start with plain TypeScript. Add Rust compiled to WebAssembly where it clearly pays off, starting with SWF export.
3. **Composite on the GPU with WebGPU.** Put the vector renderer behind a small interface so it can be replaced. Canvas2D is good enough to begin with.
4. **Use WebCodecs for video**, with Mediabunny to read and write files and FFmpeg only for what they can't do.
5. **Design the drawing model around SWF's rules from day one.** This is the hardest thing to add later.

**SWF export is the open gap.** The closest open-source competitor has ruled it out, while itch.io brought SWF hosting back in November 2026.

## 1. The landscape

### Why now

Adobe Animate is in maintenance mode: security and bug fixes, no new features. Adobe withdrew its earlier plan to discontinue it ([Adobe FAQ](https://helpx.adobe.com/animate/desktop/kb/maintenance-mode.html)).

SWF has working places to go. itch.io now runs both old and new `.swf` uploads through Ruffle, the open-source Flash player ([itch.io](https://itch.io/t/7319247/the-return-of-flash-games)). Ruffle expects most ActionScript 1/2 content to work and describes its ActionScript 3 support as "decent" and still improving ([Ruffle](https://ruffle.rs/compatibility)).

### Closest projects

| Project | What it is | Built with | Lesson |
|---|---|---|---|
| [AniCraft](https://github.com/storytold/anicraft) | Clean-room Animate clone, early alpha, started October 2026. Opens `.fla` | Rust, egui, wgpu | Lists SWF export as ["won't do"](https://github.com/storytold/anicraft/blob/HEAD/docs/parity.md) |
| [FilmCraft](https://github.com/storytold/filmcraft) | Video editor from the same team, alpha, about 20,500 GitHub stars | Rust, egui, wgpu | Rates itself about 56% ready for real work |
| [Lightningbeam](https://github.com/skykooler/Lightningbeam) | Animation, audio and video in one app: **your concept** | Rust, egui, Vello, FFmpeg | Rewritten from a Tauri/JavaScript version "to eliminate IPC bottlenecks" |
| [Bill Premo's editor](https://bill.newgrounds.com/news/post/1607118) | Flash-style editor with `.fla` import. SWF export status unclear | C#, Avalonia, SkiaSharp | Uses an edge-based drawing structure to copy Flash's merge drawing |
| [Rive](https://rive.app/blog/adobe-animate-alternative-rive-is-what-flash-should-have-become) | Commercial interactive animation tool, imports `.fla` | C++ runtime, own GPU renderer | Its [runtime and renderer](https://github.com/rive-app/rive-runtime) are MIT licensed |
| [Graphite](https://github.com/GraphiteEditor/Graphite) | Vector editor based on a node graph | Rust core, web interface | Shows a Rust core with a web UI can work |

AniCraft and FilmCraft are both MIT/Apache licensed, so you can study or reuse their code with attribution. They are also moving quickly, so "a Flash clone" alone is a weak distinction. **SWF output plus animation and video in one timeline** is a stronger one (judgement).

## 2. The app shell: Electron or native?

The evidence points both ways.

**For native:** Lightningbeam left a web-based stack over IPC cost, and AniCraft advertises "No Electron, no webview".

**For web technology:** Figma runs a C++ renderer compiled to WebAssembly, drawing through WebGPU ([Figma](https://www.figma.com/blog/figma-rendering-powered-by-webgpu/)). Descript replaced native FFmpeg bindings with WebCodecs in its video editor and saw 4K exports run two to three times faster on average ([Descript](https://www.descript.com/blog/article/the-new-descript-how-we-multiplied-the-apps-speed-and-performance)).

These agree once you look at the cause. Descript's old design was slow because it copied decoded frames around: one uncompressed 4K frame is 33 MB, or nearly 1 GB per second at 30 fps. WebAssembly running inside the window has no such process boundary to cross.

> **The rule that matters most:** decode, composite, display and encode in the same process, and keep frames on the GPU throughout.

**Recommendation: stay on Electron.** You keep the UI you have and a known browser engine on every platform. Tauri uses each operating system's own webview, so WebGPU and codec support would vary by machine.

There is also an escape hatch. Electron's `sharedTexture` module can hand a GPU texture from native code to the window as a video frame ([Electron](https://www.electronjs.org/docs/latest/api/shared-texture)). It is marked experimental, so don't depend on it yet.

**What would change this advice:** if you already preferred Rust, or needed heavy professional formats such as ProRes and camera RAW from the start, native would be the better choice.

### What your current setup can do (measured)

| Capability | Result |
|---|---|
| WebGPU, including direct video textures | Available |
| Hardware encoding | H.264 and 8-bit HEVC |
| Software-only encoding | AV1, VP9 |
| 4K hardware encoding speed | H.264 54 fps, HEVC 49 fps |
| Decoding | H.264, HEVC (including 10-bit), AV1, VP9 |
| ProRes encode or decode | Not available |
| Encoding video with transparency | Not available directly |
| `SharedArrayBuffer` for fast threads | Off until the page is [cross-origin isolated](https://developer.mozilla.org/en-US/docs/Web/JavaScript/Reference/Global_Objects/SharedArrayBuffer) |

This is one Mac. Windows and Linux will differ, so the app must check support when it runs.

## 3. Drawing vectors on the GPU

GPUs draw triangles, not curves. Every technique below is a different way around that.

| Technique | How it works | Strength | Weakness | Used by |
|---|---|---|---|---|
| **Tessellation** | Convert shapes to triangles on the CPU | Simple, runs anywhere | Curves turn angular when zoomed; every edit rebuilds triangles | [Ruffle](https://github.com/ruffle-rs/ruffle/blob/master/render/src/tessellator.rs), with lyon |
| **Stencil and cover (MSAA)** | Mark covered pixels, then fill | Handles messy overlaps | Edge quality limited by sample count | Skia Graphite uses [MSAA where it can](https://blog.google/chromium/introducing-skia-graphite-chromes/) |
| **Curves in the pixel shader** | Each pixel solves the curve equations | Sharp at any zoom | Artefacts possible where outlines cross | [Slug](https://terathon.com/blog/decade-slug.html), [Windfoil](https://arxiv.org/abs/2610.02468) |
| **Edge patches** | Special triangles along edges compute coverage | Fast, with cheap soft edges | Closely tied to one renderer | [Rive](https://rive.app/blog/how-rive-reinvented-feathering-for-the-vectorian-era) |
| **Full GPU compute** | The GPU does nearly all the work | Very high ceiling | Complex, needs modern GPUs | Vello's original renderer |
| **Sparse strips** | CPU finds the edges, GPU fills and blends | High quality, broad hardware support | CPU preparation limits huge scenes | Vello GPU, AniCraft |

### Where the field is heading

**The hybrid approach is winning.** Vello now labels its famous compute renderer experimental and names the sparse-strips version, Vello GPU, as its intended production renderer ([Vello](https://github.com/linebender/vello)). AniCraft compared the options and also chose the hybrid, because MSAA could never match its reference renderer ([decision record](https://github.com/storytold/anicraft/blob/HEAD/docs/adr/0019-gpu-stage.md)).

**A useful patent barrier is gone.** The Slug patent was dedicated to the public domain in March 2026, with reference shaders released under the MIT license ([Lengyel](https://terathon.com/blog/decade-slug.html)).

### What to use

**Now: Canvas2D.** It is GPU-accelerated and fast enough for early versions. Drawing filled 8-curve shapes at 1080p (measured, median of 10 frames, same results on two runs):

| Shapes per frame | GPU canvas | Software fallback |
|---|---|---|
| 1,000 | 3.1 ms | 13.5 ms |
| 5,000 | 11 ms | 59 ms |
| 10,000 | 19 ms | 115 ms |

A 60 fps frame allows 16.7 ms. **Avoid calling `getImageData` during playback:** Chrome can drop a canvas to the slow path after repeated reads, and my first test ran at software speed until I removed them.

**Later: evaluate Vello GPU first**, with Rive's renderer as the alternative. Vello GPU is Rust, runs on WebGL2 and wgpu, and can sample video textures directly. Its documentation also says **mask layers are unsupported and will crash**, as will some blend modes ([docs](https://docs.rs/vello_gpu/latest/vello_gpu/)). Flash relies on masks, so test that before committing, or apply masks in your own compositing step.

**Don't write your own vector renderer first.** Strokes alone are a research topic ([Levien and Uguray, 2024](https://linebender.org/gpu-stroke-expansion-paper/)).

**WebGPU is an opportunity, not an automatic win.** Figma warned that a careless port could be slower, and had to tune out regressions by batching uploads and draw calls, and by reusing GPU bindings.

## 4. The drawing model: decide this early

In most vector tools each shape is a separate object. Flash's default drawing mode is different: shapes on a layer cut into and merge with each other, and you can select a single side of an outline. Researchers call this a **planar map**, and Adobe's own paper notes that Flash was built around it ([Asente et al., 2007](https://research.adobe.com/publication/dynamic-planar-map-illustration)).

SWF stores drawings in the same way. From the [SWF 19 specification](https://open-flash.github.io/mirrors/swf-spec-19.pdf):

| SWF rule | Consequence for your app |
|---|---|
| Each edge can have a fill on both its left and right side | Store edges with two fills, or convert at export |
| Curves are quadratic (one control point) | Cubic curves from a pen tool must be approximated |
| Coordinates are whole "twips", 1/20 of a pixel | Round once, at export, not while editing |
| Shape tweens need the same number of edges and matching fill types at both ends | Your tween tool must insert matching points |
| IDs and frame counts are 16-bit | At most 65,535 of each |

The known drawback is that planar maps split paths wherever they cross, which makes them awkward to edit as whole paths. **Support both kinds:** "merge" shapes stored as edges with fills, and separate object shapes (judgement). Animate offers the same choice, and AniCraft copies it.

**Your current `Square` type is fine for learning.** Before adding a brush or paint bucket, replace it with a general path type, because those tools depend on this decision.

## 5. SWF export

This is more achievable than it sounds.

- **Writer:** Ruffle's [`swf` crate](https://github.com/ruffle-rs/ruffle/tree/master/swf) reads *and writes* SWF, under MIT/Apache licensing. I checked its source: it writes shapes, shape tweens, symbols, bitmaps, text, sound, filters and script blocks. Compiled to WebAssembly it could run inside your app, though I haven't tried that build.
- **Scripts:** simple timeline commands such as `stop` and `gotoAndPlay` can be written as ActionScript 1/2 bytecode. For ActionScript 3, the [Apache Royale compiler](https://github.com/apache/royale-compiler) still outputs SWF.
- **Testing:** Ruffle's repository includes an [exporter](https://github.com/ruffle-rs/ruffle/tree/master/exporter) that renders SWF frames to images. Compare those with your own renderer automatically.
- **Reference tool:** [JPEXS](https://github.com/jindrapetrik/jpexs-decompiler) is excellent for inspecting output. It is GPL-3, so use it as a separate tool instead of copying its code.

**Video inside SWF is the weak spot.** The format embeds only Sorenson H.263, Screen Video and VP6. H.264 is not on the list. FFmpeg can encode the first two but only decode VP6 ([FFmpeg](https://ffmpeg.org/general.html)). Expect SWF video to look dated, and warn users when a project with video is exported.

SWF should be one **export target with a compatibility checker**, not your project format (judgement). Otherwise its limits become your app's limits.

## 6. Video, audio and other formats

### The pipeline

```
file → Mediabunny (read) → WebCodecs (decode) → WebGPU (composite with vectors)
                                                   ├→ screen
                                                   └→ WebCodecs (encode) → Mediabunny (write)
```

[Mediabunny](https://github.com/Vanilagy/mediabunny) reads and writes MP4, MOV, WebM, MKV and common audio files. It can also store transparency as side data in WebM or Matroska ([docs](https://mediabunny.dev/guide/media-sources)). ProRes needs its extension package, or FFmpeg.

### Export formats

| Format | Best for | Watch out for |
|---|---|---|
| MP4 (H.264) | Sharing anywhere | No transparency; patented |
| WebM (VP9/AV1) | Web, transparency | Software encoding is slower here |
| ProRes 4444 | Handing off to other editors | Needs FFmpeg or an extension |
| PNG sequence | Lossless, simplest to build | Large |
| GIF / APNG | Short loops | GIF is limited to 256 colours per frame |
| SWF | Ruffle, Newgrounds, itch.io | Section 5 |
| Lottie | Apps and websites | Version 1.0 leaves out text, effects and blend modes ([LottieFiles](https://lottiefiles.com/blog/inside-lottiefiles/lottie-specification-v1-0-a-milestone-for-open-source-animation)) |
| [OpenTimelineIO](https://github.com/AcademySoftwareFoundation/OpenTimelineIO) | Moving edits to other video editors | Carries edits, not artwork |

**Build PNG sequence first.** It proves the engine can render any frame exactly, with no codecs involved.

### Licensing

- **FFmpeg** is LGPL, but enabling its GPL parts (including x264) applies the GPL to the whole build. Build without `--enable-gpl` and link dynamically if you want to keep your options open ([FFmpeg](https://www.ffmpeg.org/legal.html)).
- **H.264 and HEVC** are patented and royalties can apply. Mozilla advises checking with a lawyer ([MDN](https://developer.mozilla.org/en-US/docs/Web/API/WebCodecs_API/Codec_selection)). I found no clear official answer for a small free app, so settle this before selling anything.

## 7. Best practices

### Time

- **The picture is a function of time.** Rendering frame 50 must never depend on having drawn frame 49. AniCraft's core is exactly this: `evaluate(doc, frame)`.
- **Store time as whole numbers, not decimal seconds**, or edits drift. FilmCraft uses 254,016,000,000 ticks per second, but JavaScript numbers would lose exactness after about 10 hours at that rate. **705,600,000 per second** also divides evenly into 24, 25, 30, 50, 60, 23.976, 29.97 and 59.94 fps, plus 44.1 and 48 kHz audio, and stays exact for about 147 days (I checked the arithmetic).
- **Let audio drive playback.** People notice audio glitches before a dropped frame. Chromium's own media player syncs video to the sound card's clock ([Chromium](https://www.chromium.org/developers/design-documents/video/)).

Your current `setInterval` playback will drift. Replace it with "how much time has passed, so which frame should be showing?"

### Document and undo

- **Keep the document as plain data**, separate from interface state such as the selected tool.
- **Send every change through a named command.** FilmCraft does this for all project changes, which gives you undo, shortcuts, scripting and tests from one mechanism.
- **A drag is one undo step**, not hundreds.
- **Share unchanged parts between undo snapshots** instead of copying the project. Both ArtCraft apps do this.
- **Store a version number in every project file** and write files atomically, so a crash can't corrupt them. A ZIP holding JSON plus media is a sensible start. [SQLite](https://www.sqlite.org/appfileformat.html) is a strong alternative for large projects.

### Performance and memory

- **Give decoded video a total memory budget.** FilmCraft reached 12 GB with just twelve clips, because every clip kept its own decoder and frame cache ([performance notes](https://github.com/storytold/filmcraft/blob/HEAD/docs/performance.md)). In WebCodecs, always call `close()` on a `VideoFrame`.
- **Offer low-resolution proxies** for large footage, and use the originals for export.
- **Do rendering and export work off the UI thread**, using a worker with `OffscreenCanvas`.
- **Don't put per-frame pixel data in Solid.** Solid should track the document; the renderer reads from it. Your `deep(animation)` effect will need to become more selective as projects grow.

### Colour

Video compositing is usually done in linear light, while Flash and Canvas2D blend ordinary sRGB values (judgement, from general knowledge). The same transparency looks different in each. **Make it a project setting**, defaulting to sRGB for animation and SWF. Convert colours in one place.

### Correctness

- **Keep a slow, exact renderer as the reference** and test the GPU against it. AniCraft and FilmCraft both do this. AniCraft's GPU output matched to within 1 step in 255, and its decision record specified that exports always use the CPU version.
- **Compare rendered frames with saved images in automated tests** from early on.
- **Expect GPUs to fail.** Test the device at startup and fall back if it misbehaves.

## 8. Suggested order

Each step is useful by itself and tests the riskiest assumption left.

1. **Engine:** `evaluate(document, time)`, exact time, commands and undo, separate from Solid.
2. **Real shapes:** paths with curves, multiple layers, symbols.
3. **PNG sequence, then MP4 export:** proves rendering is repeatable.
4. **Small SWF export:** one shape and one tween playing in Ruffle. *Do this before the drawing tools grow*, because it tests your shape model.
5. **One video clip under a vector layer**, with audio driving playback. This is the real test of the combined idea.
6. **GPU renderer:** try Vello GPU once Canvas2D is measurably too slow.

After step 5 you'll know whether the concept holds up on this stack.

## 9. What remains uncertain

- **Vello GPU's mask support** needs hands-on testing. It is the biggest open question for the renderer.
- **Windows and Linux** performance and codec support were not measured.
- **Canvas2D numbers** cover simple solid shapes. Gradients, filters and blending will cost more.
- **Closed-source tools** such as Toon Boom Harmony, Moho and Cavalry publish little about their engines, so they are missing here.
- **Competitor claims** (readiness, speed, `.fla` import) come from the projects themselves. I didn't run them.
- **Adobe's FAQ** blocked direct access, so I read it through search results.
