# How "The Moon Slipped" was made

*The Moon Slipped* is the sample project for M5: 28 seconds, 1920×1080, 24 fps. A sleepy moon falls into a lake. A fox fishes it out, slings it back into the sky, and gets to keep its nightcap.

![Twelve shots from the film, with their frame numbers](images/moon-shots.jpg)

Claude made it in December 2026. It's a script, not something drawn by hand, but the script only uses commands the app has. Each one is what a tool or menu does: draw a cel, make a scene, tween, set a keyframe, split, fade. So the result is an ordinary project, and everything in it can be opened and changed. No pictures, videos or sounds came from anywhere else.

| Part | Where |
|---|---|
| The film | [`moon.rs`](../crates/app/examples/samples/moon.rs) |
| The music and sounds | [`tune.rs`](../crates/app/examples/samples/tune.rs) |
| The helpers all the samples share | [`main.rs`](../crates/app/examples/samples/main.rs) |

To make it again, which replaces `samples/M5 The Moon Slipped.live`:

```bash
cargo run --release --example samples -- ~/Downloads samples M5
```

## What's in it

- 21 scenes, some inside others
- 1,210 drawings
- 635 keyframes
- 5 sound files, 6 locked swatches, 3 titles, and 3 sound layers with reverb

## 1. Timing first

The music is a waltz at 90 beats a minute. At 24 fps, one bar is exactly 48 frames, so the film is 14 bars, or 672 frames. The big moments were put on that grid before anything was drawn, and the tune was written around them:

| Frame | What happens | In the music |
|---|---|---|
| 0 | The moon snores | The waltz starts |
| 120 | It slips | The accompaniment stops and the tune runs down |
| 144 | Splash | Half a bar with almost nothing |
| 212 | The nightcap lands on the fox | |
| 276 | The hook finds the moon | |
| 288 to 336 | Three pulls, each harder | Three rising pairs of notes |
| 336 | It pops out of the water | |
| 432 to 480 | Swung around and around | Quick notes winding up |
| 480 | Let go | The tune runs back up |
| 512 | Home | |
| 596 | "good night" | The tune winds down to a last, rolled chord |

The times are named at the top of `moon.rs` (`SLIP`, `HIT`, `POP` and so on), and most of what depends on them moves with them.

## 2. Characters from simple shapes

Everything is ovals, rounded rectangles, curves and lines. Each part is a scene of its own:

- **The moon** is a circle over a slightly larger, darker one, with a few craters. Its light is three see-through circles on separate layers, so they add up toward the middle. Each grows and shrinks by a few percent.
- **Moods are separate scenes.** There are five moons and five fox heads, such as asleep, surprised and trying. A change of mood is a cut from one to the next on the same layer, which is how Flash cartoons did it.
- **The fox** is a head, body, tail, arm and rod inside a scene called **Fox and boat**, so rocking the boat moves all of it.
- **The colors** you might want to change are locked swatches: Fox, Moon, Nightcap, Boat, Cream and Ink. Changing one changes the whole film.

![The fox and boat, opened from inside the World scene](images/moon-in-the-app.png)

## 3. Tweens for weight, cels for floppy things

**Tweens** move anything solid: the moon, the boat, the heads, the camera. Three old animation habits do most of the work:

- **Squash and stretch.** The moon gets taller as it falls and flattens when it lands. Its width and height change in opposite directions, so it seems to keep its size.
- **Getting ready first.** It wobbles and lifts a little before it drops, and the fox leans in before each pull.
- **Going too far, then settling.** The boat rocks less each time after a wave.

**Frame-by-frame cels** do what a tween can't, because the shape itself changes:

- The fox's tail (12 drawings) and the weeds (12), both looping
- The rod, redrawn whenever its bend changes
- The fishing line, a new drawing on all 672 frames
- The splashes, 30 frames each, with drops that fly up and fall under gravity
- The bubbles, a new drawing every two frames

## 4. Making things touch

The hard part was keeping separate things joined. The script asks the app where something is at a frame, then puts the next thing there:

- The line runs from the tip of the rod to the moon's mouth, through the boat's rocking.
- The nightcap follows the moon's head, then floats free, then follows the fox's head.
- The moon sits in the boat and rocks with it, then swings around the tip of the rod.

By hand, you'd place these by eye. A later version could do it with parenting or a "stick to" feature. This film is a good argument for one.

## 5. One world and a camera

Everything happens in one long scene called **World**: sky, stars, two rows of hills, water, weeds, the moon, the boat. The main timeline holds one instance of it, split into five shots. Moving and scaling that instance is the camera. The shake when the moon hits the water is four small keyframes in a row.

The water's surface is one wave that slides along by a wave's length every 48 frames, so it loops without a jump.

## 6. Music and sounds

These are calculated too, from sine waves and noise:

- **The waltz:** a music box (a note with a few higher ones that fade faster), a plucked bass and a very quiet held chord
- **The whistles:** one note sliding down as the moon falls, and one sliding up as it's thrown back
- **The splash:** hiss that gets duller, a low thump, and a few drips
- **The whoosh:** hiss that swells and fades, louder each time the moon goes around

In the project, each kind has its own layer. The music, swings and splashes have reverb.

## 7. Looking, and fixing

After each change, the film was exported at half size and checked as a sheet of small pictures, like the one at the top. That turned up most of the mistakes: the title falling around the wrong corner, stars behind the lettering that looked like dirt, and the line missing the moon as it was let go.

It also found two real bugs in the app:

- **Drawing:** a straight line could lose everything past a shape that covered part of it.
- **SWF export:** the first line drawn after a filled shape was missing. The fox had one eye.

Both are fixed, and each has a test.

## What it can't tell us

A script doesn't get annoyed. It never had to find a button, undo a slip or draw a smooth curve by hand, so this film shows what the app *can* make, not how it feels to make it. That's what M6 is for.
