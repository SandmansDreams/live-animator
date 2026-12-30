import { createSignal, createStore } from "solid-js"

export interface Point {
    x: number,
    y: number
}

export interface Square {
    origin: Point
    size: number
    color: string
}

export interface Line {
    pointA: Point
    pointB: Point
    color: string
    thickness: number
}

export interface Layer {
    id: number
    frames: Record<number, Square[]>
}

export interface Animation {
    currentFrame: number,
    numFrames: number,
    fps: number,
    loop: boolean,
    layers: Layer[]
}

export const [animation, setAnimation] = createStore<Animation>({
    currentFrame: 1,
    numFrames: 24,
    fps: 24,
    loop: true,
    layers: [
        {
            id: 1, 
            frames: { 1: [
                { 
                    origin: { x: 20, y: 20 }, 
                    size: 20, 
                    color: "#e30d0d" 
                }
            ] } 
        }
    ]
})

export const [playing, setPlaying] = createSignal(false);

export function stepFrame(step: 1 | -1) {
    setAnimation((a) => {
        a.currentFrame += step;
        if (a.currentFrame > a.numFrames) a.currentFrame = 1;
        if (a.currentFrame < 1) a.currentFrame = a.numFrames;
    })
}

// Adds a square, centered on `center`, to the current frame of the first layer.
export function addSquare(center: Point) {
    const size = 20;
    setAnimation((a) => {
        const frames = a.layers[0].frames;
        frames[a.currentFrame] ??= [];
        frames[a.currentFrame].push({
            origin: { x: center.x - size / 2, y: center.y - size / 2 },
            size,
            color: "#e30d0d"
        });
    })
}

export function draw(ctx: CanvasRenderingContext2D, animation: Animation) {
    ctx.clearRect(0, 0, ctx.canvas.width, ctx.canvas.height);

    for (const layer of animation.layers) {
        for (const shape of layer.frames[animation.currentFrame] ?? []) {
            ctx.fillStyle = shape.color
            ctx.fillRect(shape.origin.x, shape.origin.y, shape.size, shape.size);
        }
    }
}