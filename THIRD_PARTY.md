# Borrowed code

Everything here allows paid, closed-source use. Keep this list up to date whenever code is copied in, and note the license and exact version.

## Copied into this project

| What | Where | From | License |
| --- | --- | --- | --- |
| Curves, and shapes that merge and cut | `crates/geom` | [AniCraft](https://github.com/storytold/anicraft) `crates/geom`, commit `fc4f9ca0523d9b213e5c411b735ebacff6e33535`. © 2026 ArtCraft Team and the AniCraft contributors | MIT or Apache-2.0, both kept in `crates/geom` |

**Changed since copying:** `planar.rs` finds nearby lines by height instead of checking all of them, so merging many strokes is faster. Its results are the same.

## Libraries

`Cargo.lock` lists every library and its exact version. As of M4 they're nearly all MIT, Apache-2.0, Zlib, BSD, ISC, BSL-1.0 or Unicode-3.0. The rest:

- **`symphonia`** and its parts (versions 0.5.5 and 0.6.1), which read audio files, plus **`option-ext`** and **`colored`**, are MPL-2.0. That's fine for a paid app as long as we don't change their code, and say where to get it.
- **The fonts built into egui** are under the Open Font License and the Ubuntu font license, which allow bundling them in an app.

- **`craft-tablet`** reads pen pressure. It comes straight from [craft-libs](https://github.com/storytold/craft-libs) at commit `a69b65ca77a0aa437159b80dd63e21fbedf9aee0`, not from crates.io. It's MIT or Apache-2.0.
- **`filmcraft-*`** reads video, audio and image files, and uses the system's own video decoders. It comes straight from [FilmCraft](https://github.com/storytold/filmcraft) 0.21.1 at commit `fe83bceacc9a6f808212da72866065186cff4f64`, and brings in more of craft-libs at commit `cdc0c31a0585ae0f2d9fe5b9409499134720c44f`. Both are MIT or Apache-2.0.
- **`cpal`** 0.18.2 plays and records sound (Apache-2.0), with **`rtrb`** 0.3.6 (MIT or Apache-2.0).
- **`parley`** 0.13.0 lays out text and finds fonts, and **`skrifa`** 0.50.0 reads the letters' shapes. Both are Apache-2.0 or MIT.
- **`jpeg-encoder`** adds the Independent JPEG Group license, **`libfuzzer-sys`** adds NCSA, and **`notify`** is CC0-1.0. All three allow paid use.

A license to the code isn't a license to the patents on H.264, HEVC and AAC. That's in section 9 of the [project plan](PROJECT_PLAN.md).

Before the first release, the app needs a screen or file with all of these license texts. Most of these licenses require it.
