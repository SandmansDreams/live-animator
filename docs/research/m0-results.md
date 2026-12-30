# M0 results

Run on 30 December 2026 on an M1 Pro MacBook. Test code was throwaway and isn't kept here.

**Verdict:** the approach works. One thing is left: playing a real phone or camera file. The test videos were generated at 1080p, 30 fps, about 16 Mbps, with a flash, a beep and a frame number built in, so every result could be checked exactly.

## Video and sound

| Test | Result |
|---|---|
| Five minutes of playback, with masked and blurred shapes on top | No skipped or wrong frames, no sound dropouts |
| Picture against sound | 4 ms apart typically, 16 ms at worst. One frame is 33 ms. No drift from start to end |
| Memory, with decoded video capped at 256 MB | 284 MB after 30 seconds, 324 MB at the end, still rising by a few MB a minute |
| Jumping to a random place | 42 to 51 ms typically, 76 ms at worst |
| Decoding speed, system decoder | 525 fps for H.264, 680 fps for HEVC |
| Decoding speed, pure Rust fallback | 393 fps for H.264, 379 fps for HEVC |
| Phone-style uneven timing and rotation | All 5,100 lookups returned the right picture |

Sync was measured inside the app, from when it drew the flash to when the system said the beep would be heard. It wasn't measured with a camera pointed at the screen.

We used the decoding parts of FilmCraft (MIT or Apache). They use the system's hardware decoder and fall back to pure Rust. FFmpeg isn't needed for these formats.

## Drawing over video

- Hard masks, soft masks, group opacity and blur all gave the right pixels in Vello.
- A blur of the whole 1080p picture took 7 ms at a small size and 21 ms at a large one. Large blurs need the usual trick of blurring a smaller copy.
- Vello's output isn't premultiplied, so we convert it before layering it over video.

## Shapes that merge and cut

AniCraft's geometry code merged, cut, split along lines, erased and bucket-filled correctly.

- **It refuses some merges.** When two edges leave a crossing almost on top of each other, it returns nothing instead of risking damage. Handing it a whole layer failed at stroke 128.
- **What fixed it:** merge only the shapes a stroke touches, and retry with a nudge of under half a pixel. Out of 1,000 strokes in six colours, 3 to 12 still wouldn't merge and stayed as separate shapes on top. No stroke was visibly damaged: at most 1 in 2,000 checked points had the wrong colour, never more than a few per stroke.
- **Speed with six colours:** 1 ms at 100 strokes, 15 to 24 ms at 1,000, with rare pauses of about a third of a second.
- **Speed with one colour:** 70 to 130 ms by 300 overlapping strokes, because they join into one huge shape. Since M0, a faster search for nearby lines cut that to 13 to 21 ms, with identical results over 2,103 test merges. Merging should still happen in the background, because rare merges take about 100 ms.

## What this changes in the build

1. Playback timing can't depend on the window redrawing. macOS stops redraws when another window covers ours, though sound carries on.
2. Ask for video by time, not by frame number, because phone footage has uneven frames.
3. Merge strokes in the background, only with what they touch.

## Not tested

- A real phone or camera file, including 10-bit HDR and variable frame rate from an actual phone
- 4K, and several videos at once
- Windows and Linux
