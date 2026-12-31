# Live Animator: project plan, part 2

Drafted 31 December 2026. [Part 1](PROJECT_PLAN.md) built the prototype. This part turns every idea on its later list into milestones, in an order where each one makes the next easier.

Part 1's ground rules, parts and rules (its sections 2 to 4) still apply. Words like *cel*, *item* and *instance* are defined in [GLOSSARY.md](GLOSSARY.md).

## 1. The order

| | Milestone | Main things in it | Size |
|---|---|---|---|
| **Match Flash** | | | |
| M7 | Color, shading and groups | Gradients, masks, blend modes, shadows, movable pivot, grouping on the stage | 2 |
| **M15a** | **Pixel brushes, moved up: next after masks** | Pixel drawings on the timeline, soft and textured brushes, brushes from Photoshop, Procreate and Clip Studio Paint | 2 |
| M8 | Speed and editing | Freezing, memory, playback warning, effect layers, closing gaps, stretching many clips, GIF and MOV | 3 |
| M9 | A new look | Visual overhaul, icons, movable panels, several projects open | 2 |
| M10 | In-betweens | Better onion skin, editing many frames, shape tweens | 2 |
| M11 | Pen, lines and distortion | Pen tool, line styles, line boil, shape brushes, ripples and waves | 2 |
| **Go past Flash** | | | |
| M12 | Camera, automation and performance | 2D camera, automation curves, live keyframing, lip sync, movement driven by sound | 3 |
| M13 | Bones | Rigs, IK, bending drawings, poses | 3 |
| | **Version 1 is ready to release here** | | |
| **Go past Moho** | | | |
| M14 | Smart bones, physics, particles | Smart bones, springs, physics, particles | 3 |
| M15b | The rest of pixels | Image editing, pixel selections, Krita's brushes | 2 |
| M16 | Video tools | Chroma key, tracking, painted video, other editors' timelines | 3 |
| M17 | Lights, infographics and generators | 2D lights and shadows, charts, ready-made effects | 2 |
| **Open it up** | | | |
| M18 | Scripting and sharing | Scripts, plugins, community packs | 3 |
| M19 | 3D | 3D models, Blender as a layer | 3 |

**What the sizes mean.** 1 is about the size of one prototype milestone, and 3 is about three of them. M1 to M5 were finished between 1 and 1¾ hours apart, so that's my building time for a size of 1. Fixing what testing turns up is on top: M6 took longer than any milestone before it. The later the milestone, the rougher its size.

**Why this order:**

- **Color goes first** because it changes how every shape and layer is stored and drawn. Doing it later would mean redoing the pen tool, shape tweens and bones. It's also most of what your own `.fla` files lose today.
- **Speed goes before the heavy features.** Bones, particles and line boil all need freezing to stay smooth.
- **The new look goes before the features that add panels**, so those panels are only built once.
- **Pixel brushes were moved up** because you asked for them first. The rest of M7 comes after them. They don't need anything from the milestones in between.
- **Bones wait for the camera** because both need the same new thing: layers that move together, driven by keyframes.
- **Painting over video waits for M15b**, because it needs pixel brushes and tools to edit pictures.

## 2. Left over from the prototype

These need a person or a device, so they run alongside M7 and don't hold it up.

- [ ] A Wacom tablet on Windows
- [ ] The Huion's side button on Windows
- [ ] A real phone or camera video
- [ ] Voice recording with a real microphone
- [ ] An MP4 uploaded to YouTube
- [ ] A few animators make something short, and we collect what annoyed them
- [ ] A CS3 `.fla`, and a CS4 one with photos in it

**The animators matter most.** Part 1 said we'd order this list by what they ask for. If they all want the same thing, it moves up.

## 3. What we don't have to write

AniCraft, FilmCraft and craft-libs already contain working code for much of this list. All three are MIT or Apache-2.0, so a paid app can use them.

| For | What's there | Where |
|---|---|---|
| Shape tweens | Turning one outline into another, with matching points you can set | Already in our `crates/geom` |
| Bones | IK, joint limits, sliding joints, springs, bending shapes, painted weights | AniCraft `doc` |
| Lip sync, movement from sound | Loudness per frame, and mouth shapes from speech | AniCraft `audio` |
| Camera | Pan, zoom, turn and layer depth | AniCraft `doc` |
| Textured brushes | Paper grain and scatter | Already in our `crates/geom` |
| Photoshop brushes | Reading `.abr` | craft-libs `psd`, already in our `crates/brushes` |
| Chroma key, tracking, steadying | Working versions of each | FilmCraft `render` and `engine` |
| Finding the beat | Tempo and beat positions in a song | FilmCraft `audio-dsp` |
| Other editors' timelines | Premiere Pro XML, FCPXML, EDL and OTIO | FilmCraft `interchange` |
| 3D models | glTF, OBJ, FBX and more | craft-libs `mesh` |
| Plugins | Running add-ons safely, walled off from the computer | AniCraft `plugins` |

It isn't free, though. Each piece is written around that team's own project format, so it has to be fitted to ours, as `.fla` import was. I've confirmed that these exist and what they claim to do, but haven't run them.

## 4. When a milestone is done

Every milestone has its own pass mark, and all of these too:

- Everything new can be undone, is autosaved, and comes back after a crash.
- Projects from every earlier version still open.
- MP4 and SWF exports look like the stage. Where SWF can't do something, the app bakes it, as it does now.
- If Flash had the feature, `.fla` import brings it over.
- It passes the tests on Mac and Windows, and long films are no slower.
- New words are in the glossary.
- There's a sample project that shows it off.

**We still stop and talk if a pass mark fails.**

## 5. The milestones

### M7. Color, shading and groups

- [x] Linear and radial gradients on fills and lines, adjusted with handles on the stage
- [ ] Pictures as fills. Set aside for now, because you asked to
- [x] Masks: a layer that decides which parts of the layers under it show
- [x] Tints and other color changes on any item
- [x] Double-clicking a line or a fill selects everything of its color that it's joined to
- [x] Turning lines into fills
- [x] The drawing tools show at the pointer how big they'll draw
- [x] Blend modes on layers, such as Multiply and Screen
- [x] Drop shadow, inner shade, colored glow and bevel
- [x] A pivot point you can drag, used for turning, scaling and tweens
- [x] Finding everything that shares a color and tying it to a locked swatch
- [x] Grouping on the stage: select shapes and group them, and they move as one and never merge with or cut what they're placed on. Groups can hold other groups, and double-clicking one edits what's inside
- [ ] Scenes, titles and pictures in the same group as shapes. Set aside for now too
- [x] Grouping points: select points on fills and lines and group them, and dragging one moves them all. Selecting, grouping and taking a group apart work the same way as they do for shapes
- [x] `.fla` import brings over all of the above, apart from the two that are set aside

**How:** shapes gain two more kinds of paint, and layers gain a mask setting. SWF has gradients, masks, blend modes and most of these effects of its own, so they shouldn't need baking. Groups go here because they also change how drawings are stored, and because `.fla` import used to take Flash's groups apart. A drawing is still one flat list of shapes: each one says which groups it's in, and only shapes in the same ones merge. Scenes, titles and pictures sit on layers of their own, so grouping them with shapes needs something else. Shadows, glows and bevels are effects like any other, and in SWF and `.fla` they're Flash's own filters. Flash's gradient glows and gradient bevels come over with plain colors. An item keeps its pivot in its motion, and moving it leaves the item where it is at every keyframe. Shapes only have one while they're selected. Tying a color to a swatch works on plain colors, and not on those in gradients, effects or pixels. A mask takes in the layers right under it. In SWF it's a real mask as long as it's solid and has no pictures in it, and otherwise it's baked. A layer's blend mode mixes its finished picture, effects and all, with everything under it, also from inside a mask or a scene. Whatever puts several layers together first, such as a blur or a fade on a whole scene, keeps their blending among themselves. SWF has 8 of our 16 modes. A layer with one of the others is baked together with everything under it, which makes a big file. Flash's Subtract, Invert, Alpha and Erase are missing here, and a `.fla` that uses them gets a note.

**Memory:** a blur needs textures of its own size, so dragging its size used to fill the graphics memory until the whole computer stopped. Effects now keep at most 256 MB on top of what one draw needs, and what's far outside the window isn't blurred in.

**Watch out for:** shapes with the same paint merge. Two gradients should only merge if they're the same gradient in the same place.

**Pass:** all six Sprites screens match your SWF, gradients included, and the glows and bevels in OC Fighting Styles come over.

### M8. Speed and editing

**Speed and safety**

- [ ] Freezing a layer, or part of one
- [ ] A sign that shows whether playback is keeping up, and which layer is slowing it down
- [ ] **Lag on Windows**, worst while dragging windows around. Measure it on a real Windows PC first: the time each frame takes goes in the log, and we compare the app doing nothing, being dragged, and with its stage hidden
- [ ] Undo that uses less memory in long films. Each step copies a whole layer today
- [ ] Exports that stop holding on to more memory with every clip
- [ ] GIF and MOV export
- [ ] A frame counter as an option for exports: the frame number on the picture itself, for checking and giving notes
- [ ] "Collect everything": a project and all its files in one folder

**Editing**

- [ ] Deleting empty space: pick a gap and delete it, and everything later moves earlier to close it. Also all the gaps at once, on one layer or all of them
- [ ] Deleting a clip and closing the gap it leaves, in one step
- [x] Stretching several items at once: select them, hold Alt and pull the end of one, and they all stretch in proportion. It works on video, sound, scenes and drawings together
- [ ] Easier speed changes: right-click a video or sound to type a speed, pick a preset or fit it to a length. The app has speed today, but only as a number in the properties and through the Stretch tool
- [ ] Option+drag to copy whatever is selected, on the stage and on the timeline
- [ ] Arrow keys to nudge what's selected on the stage by a pixel, or by ten with Shift. With nothing selected they step through frames, as they do now
- [x] Locking a layer, so nothing on it can be selected on the stage or changed by accident. Only what's about the whole project still reaches it, such as the frame rate and the colors of swatches. Done early, along with M7
- [ ] Copying the frames of a layer without what's in them: the same lengths and keyframes, with empty drawings to fill in
- [ ] A grid around each pixel when you're zoomed in close on a painting
- [ ] Choosing whether a sound keeps its pitch when its speed changes. It always does today
- [ ] Effect layers: an effect with a start and an end that changes everything under it, picture and sound. **The design is waiting on you**, see section 8

**Watch out for:** Alt already means "insert" while you drag an item by its middle. Pulling the end of an item is a different drag, so the two don't clash. Option+drag to copy does clash with it, because Option and Alt are the same key. So inserting has to move to another key, and we pick that one together.

**How:** a frozen layer's frames go in a cache folder outside the project, so projects stay small. Lost frames are made again.

**Pass:** a scene too heavy to play smoothly does once it's frozen, and a two-hour film with 3,600 clips can be edited and exported without memory climbing. Ten clips with gaps between them can be closed up and stretched to fit a song in two drags.

### M9. A new look

- [x] A visual overhaul: spacing, colors, type and timeline. You picked Studio, with each tool's name and key under its icon
- [x] Icons for every tool and button, and for the app itself
- [x] Hints about what to do next, descriptions for the buttons, and a list of every shortcut to search
- [ ] Panels you can move, stack and save as layouts
- [ ] Appearance settings
- [ ] Coloring frames: give frames on the timeline a color of your choice, to tell them apart at a glance
- [ ] More than one project open, in tabs, with copy and paste between them

**Decide here:** keep egui or replace it. **I recommend keeping it.** It has held up with a tablet on Windows, and what bothered us, the lag on long strokes, turned out to be our own code. Replacing it means rewriting the app part, about 7,000 lines so far, and every later feature makes that worse, so this is the last cheap moment.

**Pass:** you'd show a screenshot of it to a stranger.

### M10. In-betweens

- [ ] A better onion skin, with ideas from Callipeg:
  - Placing its pictures between two drawings, as a guide to draw over. One point on each sets where it goes, and two also set its size and angle
  - Following an arc, and snapping the spacing to halves, thirds or quarters
  - Moving a drawing in the onion skin without moving the real one
  - Choosing its colors and strength
  - Snapping to what's in it while drawing and moving, vector points most of all
- [ ] Changing the drawings on several frames at once: move, scale, turn, recolor and erase
- [ ] Shape tweens, with matching points you can set when the guess is wrong
- [ ] `.fla` shape tweens come over as shape tweens, not as a drawing for each frame

**How:** the outline-matching code is already in the project. SWF has shape tweens of its own.

**Pass:** you in-between a head turn faster than you could in Flash.

### M11. Pen, lines and distortion

- [ ] A pen tool for placing points and curves
- [ ] Line styles: dashed, dotted, tapered and textured, and ones you make yourself
- [ ] Automatic line boil, matching Moho's:
  - Part of the line style, and it works on plain lines too, which Moho's doesn't
  - A number sets how many frames pass between changes
  - At 0, lines boil only while the drawing moves
- [ ] Turning a shape into a brush
- [ ] Effects that bend what they're on: ripple, wave, twirl, bulge, wobble and heat haze. They go on a shape group, an item, a layer or everything, and their size, speed and strength can have keyframes

**How:** boiled lines are worked out from the drawing and the frame number, never stored. The same frame always looks the same, so scrubbing and exports agree and the file doesn't grow. Ripples and waves work the same way. On drawings they bend the outlines, so edges stay sharp at any size. On video, pictures and pixels they bend the image.

**Watch out for:** SWF can't bend things by itself, so a rippling drawing is baked into a drawing for each frame.

**Pass:** one held drawing boils for ten seconds at full speed and looks redrawn, not shaken. A drawn flag waves and a video ripples like water, both at full speed.

### M12. Camera, automation and performance

- [ ] A 2D camera that moves, zooms and turns, with keyframes
- [ ] Layers can be nearer or farther, so they slide past each other as the camera moves
- [ ] The camera in `.fla` files comes over
- [ ] Live keyframing: press record, move something while the timeline plays, and get a clean set of keyframes
- [ ] Lip sync: pick a scene of mouth drawings and a voice, and get a first pass to correct
- [ ] Automation: any knob on an effect or a clip can change over time, drawn as a curve right on the timeline. That covers volume, left and right, speed, how see-through something is, and every effect. Today effects have keyframes and sounds have a volume curve, but each is edited in its own place and speed can't change over time
- [ ] Movement driven by sound: any knob can follow a sound's loudness, its bass, middle or treble, or its beats, with settings for how strong and how smooth
- [ ] Matching the frame rate to a song's tempo (BPM), so every beat lands on a whole frame. At 24 fps a 175 BPM beat lasts 8.23 frames; at 23⅓ fps it lasts exactly 8

**How:** each timeline can have one camera, shown as a row at the top. A scene can have its own. Automation, live keyframing, sound and later bones all end up as the same kind of curve, so it's built first and the rest feed into it. Movement driven by sound is worked out from the sound itself, so the same frame always looks the same, and it can be turned into keyframes to edit by hand.

**Watch out for:** a speed that changes over time moves everything after it inside the clip, so cuts and the volume curve have to follow.

**Pass:** you make a ten-second shot with a camera move, a character moved by hand in real time, and a talking mouth, without placing a single keyframe yourself. A drawing pulses to a song's bass, and a video slows down and speeds back up along a curve.

### M13. Bones

Moho's bone system is the one to match. This milestone is the part you'd use every day, and M14 adds the rest.

- [ ] Drawing a chain of bones over a character, and changing each one's parent and strength
- [ ] Attaching whole layers, single points or a soft area around each bone
- [ ] Bending drawings and pictures
- [ ] Inverse kinematics (IK): pull a hand or foot and the limb follows. It can be turned off per bone
- [ ] Targets that hold a hand or foot in place while the body moves, and pinning
- [ ] Limits on how far a joint turns, so a knee can't bend backwards
- [ ] Poses that tween, and a library of saved ones

**How: the bones belong to the scene, and the poses belong to each instance.** You rig a character once, and every place you use it can move differently. Fix the drawing and it's fixed everywhere.

**Watch out for:** SWF has no bones. Parts that only move export as motion, and parts that bend are baked into a drawing for each frame.

**Pass:** you rig one of your stick figures and make it walk with its feet planted, and then place it twice in one shot doing two different things.

## Version 1

After M13 the app does what Flash did, plus video, sound, a camera and bones. That's enough for part 1's test: **an animator friend finishes and publishes a short cartoon made entirely in it.** Everything after this becomes an update that gives people a reason to come back.

Before anyone outside your friends gets it:

- [ ] Decide how it makes money
- [ ] A final name, with a trademark search
- [ ] A lawyer's answer on H.264 and AAC patents
- [ ] Signed installers for Windows and Mac, so people don't get a security warning. Both cost money
- [ ] A way to update the app
- [ ] A short guide inside the app

### M14. Smart bones, physics and particles

- [ ] Smart bones: turning one bone plays a set of changes, to fix a bent elbow or turn a head
- [ ] Bones that stretch and squash, copy another bone's movement, or swing by themselves
- [ ] Several sets of bones for one character, such as front and side views
- [ ] Physics: weight, bouncing, ropes and soft things, saved as keyframes you can edit
- [ ] Particles: rain, sparks, smoke and leaves, made from your own drawings

**How:** [Rapier](https://rapier.rs/) for physics. It's Apache 2.0, and [its documentation](https://rapier.rs/docs/) covers joints, ropes, cloth and soft bodies. Simulations are baked, so scrubbing and exports always match.

**Pass:** a head turns from front to side with one control, and its hair settles afterwards without being animated.

### M15a. Pixel brushes

**First, painting:**

- [x] Pixel drawings next to vector ones, on the same timeline. A cel is one or the other, and a layer can hold both
- [x] A pixel brush with a size, softness, opacity and pressure, and a hard-edged setting for pixel art
- [x] An eraser, an eyedropper and a bucket that work on pixels
- [x] Onion skin, tweens, masks, effects and scenes work on them as they do on other drawings
- [x] MP4 and SWF exports, where a pixel drawing is a picture

**Then, brushes with character:**

- [x] Brush tips made from a picture, with spacing, scatter, turning and paper grain
- [x] A few good brushes to start with, and saving your own
- [x] Importing `.abr` (Photoshop) brushes
- [x] Importing `.brushset` and `.brush` (Procreate) brushes, moved here from M15b
- [x] Importing `.sut` (Clip Studio Paint) brushes, moved here from M15b. Still to be tried on a real one

**How:** a pixel drawing is stored as small square tiles, and only the ones with paint on them. A stroke only saves the tiles it changed, so undo and autosave stay small. The brush is painted by the processor, a tile at a time, and only the tiles that changed go to the graphics card. That was quick enough, and there's nothing to read back. Every core paints tiles of its own, and a tile that's solid all over is left alone for the rest of the stroke. On a 4K drawing a picture takes 3 to 7 ms with brushes up to 500 px, textured or not, and 7 to 14 ms with the biggest ones, 1000 px (measured on the Mac it's built on). Throwing 8 soft tips of 600 px far around takes about 15 ms, and 16 chalk ones of 1000 px about 40 ms. craft-libs has a reader for `.abr`.

Brushes belong to the person and not to a project, because what's painted with them is only pixels. They're in a `Brushes` folder next to the app's settings. Nobody has published how Procreate or Clip Studio Paint keep their brushes, so those two readers are our own. Procreate's was made by comparing a real set of 24 with the previews saved in it. `cargo run --release -p brushes --example sheet -- <file> <picture>` draws every brush in a file, to check another one.

**Watch out for:**

- Paint is one color for now. With a gradient picked, the brush uses its middle color and says so.
- Second tips, colors that change along a stroke, and wet or mixing paint don't come over from other apps. Importing says how many brushes had them.
- Procreate keeps a brush's size as a share, not in pixels, and its grain is in every stamp. Both are matched by eye.
- For Clip Studio Paint, only [where its pictures are](https://github.com/Loperamide/CSPExtract) is known for certain. The names of its settings are from memory, and any that don't fit are ignored.
- A whole painted drawing can be moved, but only resized or turned as a tween or a scene. Handles for it belong with selecting pixels, in M15b.
- The graphics card can hold about five or six full 4K drawings at once at 100 %. With more than that on screen they're shown with less detail.

**Pass:** a 4K drawing keeps up with the pen, and a brush pack you already use looks right.

### M15b. The rest of pixels

- [ ] Basic image editing: selecting part of a painting with a box or the lasso (which only select a whole one for now), moving, adjusting color, and drawing on imported pictures
- [ ] Grouping pixels: a selected part of a pixel drawing can be kept as its own piece, so it doesn't paint over what's under it
- [ ] Turning textures into brushes
- [ ] Importing `.kpp` (Krita) brushes

**Watch out for:**

- There's no reader for `.kpp` that we can use, so expect the shapes to come over and not every setting.

**Pass:** you cut a character out of a photo, move its arm and paint in what was behind it, without leaving the app.

### M16. Video tools

- [ ] Chroma key, for removing a green screen
- [ ] A full post-processing set: color grading, lens effects, distortion and steadying shaky video
- [ ] Tracking an object in a video, and making something follow it
- [ ] Painting over a few frames of a video and having the look carried across the rest, as EbSynth does
- [ ] Importing timelines: `.xml` (Premiere Pro, DaVinci Resolve, Final Cut Pro), `.fcpxml`, `.edl` and `.otio`

**Watch out for:** EbSynth's published code is in the public domain, but [its own notes](https://github.com/SingleZombie/ebsynth) say it uses a method Adobe has patented. Before this one's built, either a lawyer clears it or we pick another method.

**Pass:** you replace a green screen, stick a drawing to a moving hand, and open a real Premiere Pro or Resolve timeline with every cut in the right place.

### M17. Lights, infographics and generators

- [ ] Lights you place on the stage, with a color, size and strength, that can move and be automated
- [ ] Choosing which layers a light falls on, and which ones cast shadows
- [ ] Shading that makes flat drawings look rounded, worked out from their outline or painted by hand
- [ ] Charts, counters, timelines and maps that animate from numbers you type in or import
- [ ] Ready-made effects such as fire, lightning, speed lines and impacts, with knobs to adjust
- [ ] Saving anything you've built as a generator, and choosing which knobs it shows

**How:** lights need drawing to happen in stages: the art, then light and shadow, then effects such as glow. That's the "rendering pipeline" part. M7's masks and blend modes and M12's layer depth lay most of it down, and M19 uses the same lights for 3D models.

**Watch out for:** SWF has no lights, so a lit layer is baked into pictures there.

**Pass:** a torch carried past a character lights them from the right side as it goes, and a chart updates everywhere when its numbers change.

### M18. Scripting and sharing

- [ ] Scripting ("neo ActionScript"): automating the app, and driving movement with a few lines
- [ ] Plugins that add tools and effects, and can't touch the rest of the computer
- [ ] Packs of brushes, effects, characters and scenes that people can share
- [ ] Somewhere to find them

**Decide here:** the language, whether scripts can make interactive SWFs with buttons as Flash did, and whether creators can sell what they make.

**Pass:** someone who isn't us makes a plugin, and you install it.

### M19. 3D

- [ ] Importing 3D models, lighting them with M17's lights, and moving them on the timeline
- [ ] A 3D camera that shares M12's controls
- [ ] Streaming Blender in as a layer

**Watch out for:** Blender's license is the GPL, which our app can't use. The add-on inside Blender has to be a separate, open-source program that sends pictures to ours. [Blender's own FAQ](https://www.blender.org/support/faq/) allows closed programs that work outside Blender, but streaming between the two is a gray area. Ask the lawyer first.

**Pass:** a 3D model turns behind a drawn character, and changing it in Blender changes it here.

### Can happen any time

- **Older `.fla` files**: MX 2004, MX and Flash 5. Each is laid out differently inside, and none is officially documented. We have eight small MX files with matching SWFs, and nothing from the other two. If your friends have piles of these, it can go right after M7.
- **iPad and tablets.** The libraries we draw and build the window with have some iPad support, which we haven't tried. What needs the most work is the interface: everything assumes a mouse, a keyboard and a wide screen. Opening files, reading video and the Apple Pencil need checking too. Do it after version 1 at the earliest, and start with a throwaway test that only opens a project and draws on it with a Pencil
- **Emoji in titles**, which don't show yet.
- **4K**, which hasn't been tried.

## 6. Risks

| Risk | What we do about it |
|---|---|
| **This is four apps in one**: Flash, Moho, a paint program and a video editor | Stop at version 1 and release it. Nothing after M13 is needed for the first cartoon |
| **Fast building hides problems.** The tests missed the last five bugs, and you found all of them | You try each milestone before the next one starts |
| **It slows down as it grows** | Every milestone reruns the long-film and long-stroke measurements |
| **Borrowed bones or tracking may not fit or work well** | Try each one in a throwaway test first, as M0 did |
| **AniCraft's team builds the same thing** | They already have bones and a camera. What sets ours apart is one timeline for video, sound and animation, and how it feels to use |
| **Patents and licenses**: H.264, EbSynth's method and Blender | One visit to a lawyer covers all three. H.264 has to be settled before version 1 |

**If it gets too big**, cut in this order: 3D, scripting, infographics, painted video, particles. **Never cut** M7 to M9.

## 7. Where every idea went

| Idea | Where |
|---|---|
| Rest of `.fla` import: gradients, masks, color changes, blend modes, shadows, dashed lines, camera | M7, M10, M11, M12 |
| Pivot point for transforms | M7 |
| Drop shadow and inner shade | M7 |
| Grouping things on the stage so they don't merge | M7 for shapes, M15b for pixels |
| Grouping points so they move together | M7 |
| Finding a color and tying it to a locked swatch | M7 |
| Coloring frames on the timeline | M9 |
| Freezing | M8 |
| Showing whether playback is real time or lagging | M8 |
| GIF and MOV | M8 |
| Frame counter on exports | M8 |
| "Collect everything" | M8 |
| Option+drag to copy | M8 |
| Arrow keys to nudge | M8 |
| Layer locking | M8, done with M7 |
| Copying frames without their content | M8 |
| Pixel grid when zoomed in | M8 |
| Snapping to the onion skin | M10 |
| Deleting empty space and moving later things earlier | M8 |
| Stretching several clips at once | M8 |
| Editing the speed of video and audio | M8, and M12 for speed that changes over time |
| Effects on the whole timeline at once | M8 |
| Automation for effects and clips | M12 |
| Things that react to sound | M12 |
| Lights and the rendering pipeline | M17 |
| Visual overhaul | M9 |
| Icons | M9 |
| Movable panels and appearance settings | M9 |
| Several projects open at once | M9 |
| Better onion skin and in-between help | M10 |
| Editing several frames at once | M10 |
| Shape tweens | M10 |
| Pen tool | M11 |
| Line styles | M11 |
| Line boil, as in Moho | M11 |
| Ripple, wave and other effects on shapes and layers | M11 |
| Shapes and textures into brushes | M11 for shapes, M15b for textures |
| 2D camera | M12 |
| Live keyframing | M12 |
| Lip sync | M12 |
| Frame rate matched to BPM | M12 |
| Bones and IK | M13, M14 |
| Physics | M14 |
| Particles | M14 |
| Pixel brushes and pixel animation | M15a |
| Image editing | M15b |
| Importing `.abr` | M15a |
| Importing other brushes | M15a, and M15b for Krita's |
| Lag on Windows | M8 |
| iPad and tablets | After version 1 |
| Chroma key and post-processing | M16 |
| Object tracking | M16 |
| EbSynth-style painting | M16 |
| Importing `.xml` and other timelines | M16 |
| Infographic tools | M17 |
| Premade effect generators | M17 |
| Scripting | M18 |
| Community assets, effects, brushes and plugins | M18 |
| 3D models and Blender | M19 |
| `.fla` from before Flash 8 | Any time |

## 8. Yours to decide

Each has a recommendation, which is what the plan assumes until you say otherwise.

| Question | Recommendation |
|---|---|
| Is this the right order? | Yes, unless your friends ask for something else |
| Is version 1 the right place to stop and release? | After M13. Stopping after M12 would be quicker, but bones are the idea you've described in the most detail |
| Should poses belong to each instance, or to the scene? | To each instance, so one character can do different things |
| How should effects on everything work? | **Effect layers.** A layer that holds effects, each with a start and an end, changing every layer under it. On top of everything it's a master track. Lower down it only changes what's beneath. The effects you can put on the whole timeline today stay, for things that never stop, like a volume limit |
| How far should lights go? | 2D lights and shadows on drawings first, in M17. 3D adds to them in M19 |
| Keep egui? | Yes, decided for good at M9 |
