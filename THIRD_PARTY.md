# Borrowed code

Everything here allows paid, closed-source use. Keep this list up to date whenever code is copied in, and note the license and exact version.

## Copied into this project

| What | Where | From | License |
| --- | --- | --- | --- |
| Curves, and shapes that merge and cut | `crates/geom` | [AniCraft](https://github.com/storytold/anicraft) `crates/geom`, commit `fc4f9ca0523d9b213e5c411b735ebacff6e33535`. © 2026 ArtCraft Team and the AniCraft contributors | MIT or Apache-2.0, both kept in `crates/geom` |

**Changed since copying:** `planar.rs` finds nearby lines by height instead of checking all of them, so merging many strokes is faster. Its results are the same.

## Libraries

`Cargo.lock` lists every library and its exact version. As of M2 they're nearly all MIT, Apache-2.0, Zlib, BSD, ISC, BSL-1.0 or Unicode-3.0. The rest:

- **`option-ext`** and **`colored`** are MPL-2.0. That's fine for a paid app as long as we don't change their code.
- **The fonts built into egui** are under the Open Font License and the Ubuntu font license, which allow bundling them in an app.

- **`craft-tablet`** reads pen pressure. It comes straight from [craft-libs](https://github.com/storytold/craft-libs) at commit `a69b65ca77a0aa437159b80dd63e21fbedf9aee0`, not from crates.io. It's MIT or Apache-2.0.

Before the first release, the app needs a screen or file with all of these license texts. Most of these licenses require it.
