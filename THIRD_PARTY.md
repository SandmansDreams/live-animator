# Borrowed code

Everything here allows paid, closed-source use. Keep this list up to date whenever code is copied in, and note the license and exact version.

## Copied into this project

| What | Where | From | License |
| --- | --- | --- | --- |
| Curves, and shapes that merge and cut | `crates/geom` | [AniCraft](https://github.com/storytold/anicraft) `crates/geom`, commit `fc4f9ca0523d9b213e5c411b735ebacff6e33535`. © 2026 ArtCraft Team and the AniCraft contributors | MIT or Apache-2.0, both kept in `crates/geom` |
| Reading `.fla` files from Flash 8 to CS4 | `crates/fla-binary` | AniCraft `crates/fla`, same commit. Changed since: reads CS4's layout and filters, and likely CS3's | MIT or Apache-2.0, both kept in `crates/fla-binary` |
| The Inter fonts, Regular and SemiBold | `crates/app/assets/fonts` | [Inter](https://github.com/rsms/inter), by way of craft-libs commit `a69b65ca77a0aa437159b80dd63e21fbedf9aee0`. © 2016 The Inter Project Authors | Open Font License 1.1, kept in the same folder |
| Files for testing `.fla` files | `crates/fla/tests/files` | AniCraft's own test files, same commit. `flash8-tester.fla` was made for it by goodtestingtube | MIT, both licenses kept in the same folder |

**Changed since copying:** `planar.rs` finds nearby lines by height instead of checking all of them, so merging many strokes is faster, with the same results. It also cuts straight curves with uneven handles in the right place. They used to lose the part past whatever they crossed.

## Libraries

`Cargo.lock` lists every library and its exact version. As of M5 they're nearly all MIT, Apache-2.0, Zlib, BSD, ISC, BSL-1.0 or Unicode-3.0. The rest:

- **`symphonia`** and its parts (versions 0.5.5 and 0.6.1), which read audio files, plus **`option-ext`** and **`colored`**, are MPL-2.0. That's fine for a paid app as long as we don't change their code, and say where to get it.
- **The fonts built into egui** are under the Open Font License and the Ubuntu font license, which allow bundling them in an app.

- **`egui-phosphor`** 0.15 has the icons, from [Phosphor](https://phosphoricons.com). The library is MIT or Apache-2.0, and the icons are MIT, with their license in `crates/app/assets/fonts`.
- **`craft-tablet`** reads pen pressure. It comes straight from [craft-libs](https://github.com/storytold/craft-libs) at commit `a69b65ca77a0aa437159b80dd63e21fbedf9aee0`, not from crates.io. It's MIT or Apache-2.0.
- **`filmcraft-*`** reads video, audio and image files, and uses the system's own video decoders. It comes straight from [FilmCraft](https://github.com/storytold/filmcraft) 0.21.1 at commit `fe83bceacc9a6f808212da72866065186cff4f64`, and brings in more of craft-libs at commit `cdc0c31a0585ae0f2d9fe5b9409499134720c44f`. Both are MIT or Apache-2.0.
- **`cpal`** 0.18.2 plays and records sound (Apache-2.0), with **`rtrb`** 0.3.6 (MIT or Apache-2.0).
- **`parley`** 0.13.0 lays out text and finds fonts, and **`skrifa`** 0.50.0 reads the letters' shapes. Both are Apache-2.0 or MIT.
- **`swf`** 0.5.0, from [Ruffle](https://github.com/ruffle-rs/ruffle), writes SWF files (MIT or Apache-2.0).
- **`filmcraft-export`** and **`filmcraft-isobmff`** write MP4 files, and craft-libs' **`craft-video`** and **`craft-audio`** encode H.264, AAC and MP3. They come from the same commits as `filmcraft-*` above.
- **`craft-psd`** reads Photoshop's brush files, and **`craft-plist`** the settings in Procreate's. They come from craft-libs at commit `cdc0c31a0585ae0f2d9fe5b9409499134720c44f` (MIT or Apache-2.0). The rest of reading Procreate's and Clip Studio Paint's brushes is our own code.
- **`image`** 0.25.10 and **`flate2`** write PNG, JPG and compressed data, and **`kurbo`** 0.13.2 turns curves into the kind SWF uses. All are MIT or Apache-2.0.
- **`jpeg-encoder`** adds the Independent JPEG Group license, **`libfuzzer-sys`** adds NCSA, and **`notify`** is CC0-1.0. All three allow paid use.

- **`anicraft-xfl`** and **`anicraft-doc`** read `.fla` files from CS5 and later, with AniCraft's other parts that those need. They come straight from [AniCraft](https://github.com/storytold/anicraft) at the same commit as the copied code above, and bring in more of craft-libs at commits `ab3f6a7693b1012044e97451f6c4ac07919c92d5` and `ac3014720fcd6be775fcb45f18463cc8ef5657cf`. All are MIT or Apache-2.0, and so are the other libraries that came with them, apart from **`fontdb`** (MIT).

A license to the code isn't a license to the patents on H.264, HEVC and AAC, and exporting MP4s uses two of them. That's in section 9 of the [project plan](PROJECT_PLAN.md).

The folder for testers includes all of these license texts in `Licenses.txt`, made by [`tools/package.py`](tools/package.py). Most of these licenses require it, so every build we give to anyone needs that file.
