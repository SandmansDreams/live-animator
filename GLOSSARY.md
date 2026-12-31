# Live Animator

A video editor with a full animation studio inside it. These are the words we use for its parts, in the app, the code and the project plan.

## Language

### The project

**Project**:
Everything that makes up one piece of work: its main timeline, library, palette and settings.
_Avoid_: Document, movie, animation

**Library**:
The project's collection of scenes and media, ready to be placed on a layer.
_Avoid_: Media pool, assets, bin

**Media**:
A video, audio or image file from outside the project that the project refers to.
_Avoid_: Footage, asset, source

**Stage**:
The rectangle where the picture is made. Whatever falls outside it doesn't appear in an export.
_Avoid_: Canvas, viewport, artboard

**Picture**:
What the stage looks like at one moment, with every layer and effect applied.
_Avoid_: Frame, render, image

### The timeline

**Timeline**:
An arrangement of layers over time.
_Avoid_: Sequence, composition

**Main timeline**:
The timeline that is the finished project from start to end. It can hold anything a scene can, including scenes.
_Avoid_: Master, root, project timeline

**Scene**:
A reusable piece of the project with its own timeline, kept in the library. It can be as big as a whole shot or as small as a blinking eye, and can hold other scenes.
_Avoid_: Symbol, actor, movie clip, component

**Instance**:
One placement of a scene on a layer, with its own position, length and effects. Changing the scene changes every instance.
_Avoid_: Copy

**Edit in place**:
Opening a scene where one of its instances stands, with everything around it faded but still showing.

**Loop point**:
The mark on an instance where its scene starts again, because the instance is longer than the scene.

**Frame**:
One step of the timeline, at the project's frame rate. It is a position in time, never a drawing.
_Avoid_: Cell, tick, step

**Playhead**:
The moment the stage is currently showing.
_Avoid_: Cursor, current frame

**Layer**:
One row of a timeline, holding any mix of items but playing only one at a time, except during a transition. Higher layers cover lower ones.
_Avoid_: Track, channel

**Hidden layer**:
A layer that is turned off, so it's neither seen nor heard.
_Avoid_: Muted, disabled

**Guide layer**:
A layer that's only there to work from, such as a rough sketch or a reference video. It shows on the timeline it belongs to, but never in an export or in the instances of a scene.
_Avoid_: Reference layer, template layer

**Locked layer**:
A layer whose artwork can't be changed, or selected on the stage, until it's unlocked. It still shows and it's still exported. Unrelated to a locked swatch.
_Avoid_: Frozen layer, protected layer

**Mask layer**:
A layer that decides which parts of the masked layers right under it show: only where it has artwork, and less where that's see-through. It isn't seen itself, except on the stage while it's the current layer.
_Avoid_: Matte, clipping layer

**Masked layer**:
A layer that only shows where the mask layer above it lets it.
_Avoid_: Clipped layer

**Blend mode**:
How the colors of a layer mix with everything under it, such as Multiply for shadows and Screen for light. Normal just covers it.
_Avoid_: Compositing, transfer mode

**Item**:
Anything placed on a layer: a cel, a frame group, an instance, a clip or a title.
_Avoid_: Block, element, object

**On-grid / off-grid**:
Whether an item starts exactly on a frame. Only clips can be off-grid.
_Avoid_: Snapped, unsnapped

**Snapping**:
The pull that lines something up with what it's dragged near. An item snaps to frames, the playhead and the edges of other items, including off-grid ones. A point snaps to other points and to lines, and joins them.
_Avoid_: Magnet, align

**Link**:
A tie between items on different layers that makes them move together. A video clip arrives linked to its sounds. Cels become a frame group when they're linked.
_Avoid_: Group, attach, sync

**Frozen**:
Said of a layer, or part of one, that has been rendered ahead of time so it plays back smoothly. It can't be edited until it's unfrozen.
_Avoid_: Locked, cached, baked

### Animation

**Cel**:
One drawing held on a layer for one or more frames.
_Avoid_: Frame, keyframe, exposure

**Hold**:
The number of frames a cel stays on screen.
_Avoid_: Exposure, duration, length

**Frame group**:
A run of cels on one layer that moves as one item. It holds only cels, it can have a name, and each copy is independent.
_Avoid_: Group, clip, nested clip

**Keyframe**:
A value set at a moment in time, such as a position, a volume or an effect's strength. It is never a drawing.
_Avoid_: Key, cel

**Gradient**:
Colors that run into each other across a fill or along a line. A linear one goes from one side to the other, and a radial one from the middle outwards.
_Avoid_: Ramp, blend

**Tint**:
A color mixed into everything an item, layer or timeline shows, by some amount.
_Avoid_: Color overlay, colorize

**Path**:
The way something moves from one keyframe to the next. It's straight until it's bent.
_Avoid_: Motion guide, trajectory

**Motion tween**:
Movement the app fills in between one keyframe and the next. A cel, frame group, instance, video or image can have one, and stays the kind of item it was.
_Avoid_: Classic tween, interpolation

**Easing**:
How a tween speeds up or slows down on its way from one keyframe to the next.

**Shape tween**:
A change of outline the app fills in between one cel's drawing and the next.
_Avoid_: Morph

**Onion skin**:
Faint views of neighboring cels, shown on the stage as a drawing guide.
_Avoid_: Ghosting

**Live keyframing**:
Recording keyframes by moving something by hand while the timeline plays.
_Avoid_: Motion capture, performance recording

### Drawing

**Drawing**:
The artwork inside a cel, either vector or pixel.
_Avoid_: Frame, image, sketch

**Pixel drawing**:
A drawing made of colored dots, painted with the pixel brush. A drawing is made of either pixels or shapes, never both.
_Avoid_: Raster, bitmap, image

**Tile**:
A small square of a pixel drawing, 64 pixels on each side. It's what gets stored and shared between drawings, and nobody sees it in the app.

**Pixel brush**:
What pixels are painted with: a tip, maybe paper, and settings such as size and spacing. Brushes belong to the person using the app, not to a project.
_Avoid_: Preset, sub tool

**Tip**:
The shape a pixel brush leaves when it touches the drawing once, either a circle or a picture.
_Avoid_: Nib, shape

**Stamp**:
One mark of a tip. A stroke of a textured brush is many of them in a row, and the spacing is how far apart they are.
_Avoid_: Dab

**Flow**:
How much paint each stamp leaves. Stamps on top of each other add up, but never past the brush's opacity.

**Paper**:
A picture of bumps and dips that a pixel brush brings out. It stays in place under the drawing, and repeats.
_Avoid_: Grain, texture

**Brush set**:
Brushes that are listed together, such as all the ones from one file.
_Avoid_: Pack, library

**Shape**:
A filled or outlined area in a vector drawing. Shapes in the same drawing merge with and cut into each other.
_Avoid_: Object, path

**Fill**:
A shape that is a colored area. The brush draws fills.

**Line**:
A shape that is a path with a width.
_Avoid_: Stroke, outline

**Shape group**:
Shapes on the stage that are kept together and don't merge with others. Unrelated to a frame group.
_Avoid_: Group, drawing object

**Point group**:
Points on fills and lines that are kept together, so dragging one moves them all. Unrelated to a frame group.
_Avoid_: Group

**Palette**:
The project's set of swatches and locked swatches.
_Avoid_: Color library

**Swatch**:
A color saved in the palette. Changing it leaves existing artwork alone.
_Avoid_: Palette color

**Locked swatch**:
A swatch that stays tied to everything colored with it, so changing it changes all of them.
_Avoid_: Global color, linked color

**Pivot**:
The place something turns and scales around. It starts in the middle, and can be dragged.
_Avoid_: Anchor point, registration point, transformation point

### Text

**Title**:
Text placed on a layer. It can be retyped at any time, until it's broken into shapes.
_Avoid_: Caption, text box, label

### Video and audio

**Clip**:
A video, sound or image placed on a layer.
_Avoid_: Block, segment

**Sound**:
One piece of audio on a timeline. It's the audio kind of clip.
_Avoid_: Audio clip, audio track

**Audio**:
Anything heard, in general. One piece of it on a timeline is a sound.

**Waveform**:
The drawn outline of a sound's loudness.

**Volume curve**:
How loud a sound plays from moment to moment, shaped by dragging its volume points.
_Avoid_: Envelope, automation

**Recording**:
A sound made in the app with a microphone. It's saved as a file, so it's media like any other.
_Avoid_: Take, voiceover

### Editing

**Trim**:
Changing where a clip starts or ends within its media.
_Avoid_: Crop, resize, cut

**Extend**:
Holding an item for longer, with what comes after it moving later to make room.
_Avoid_: Insert frame, ripple

**Remove**:
Taking frames off the timeline, with or without closing up after them. Deleting artwork leaves its frames there, empty.
_Avoid_: Delete frame, clear frame

**Stretch**:
Changing how fast an item plays, so it fills more or less time. What's in the way is pushed along.
_Avoid_: Retime, resize

**Split**:
Cutting one item into two at one moment, which can be between frames.
_Avoid_: Razor, cut, slice

**Break into frames**:
Turning a video clip into a run of cels, each holding one picture from the video that can be drawn on. Sounds can only be split.
_Avoid_: Split, explode, rasterize

**Overwrite**:
Placing an item so it replaces whatever is under it.
_Avoid_: Replace

**Insert**:
Placing an item so everything after it on that layer moves later.
_Avoid_: Push, ripple

### Effects and output

**Transition**:
A change from one item to the next on the same layer while the two overlap, such as a crossfade.
_Avoid_: Fade, wipe

**Crossfade**:
A transition where one item fades out while the next fades in.
_Avoid_: Dissolve

**Fade**:
An effect that brings one item in gradually, or lets it go. It doesn't need a neighbor.

**Effect**:
A change to how an item, layer or whole picture looks or sounds, which leaves the original untouched. It does nothing where it doesn't apply.
_Avoid_: Filter, plugin, post-processing

**Export**:
A finished file made from the project, such as an MP4 or SWF. Exporting never changes the project.
_Avoid_: Publish, render

**Preview**:
A quick, lower-quality render of a scene or project, made for watching and not for sharing.
_Avoid_: Draft, test movie, proxy

**Bake**:
Turning something calculated, such as an effect, a video or a simulation, into fixed pictures, keyframes or audio.
_Avoid_: Flatten, rasterize, convert
