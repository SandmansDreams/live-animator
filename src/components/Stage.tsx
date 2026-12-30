import { createEffect, deep } from "solid-js";
import { addSquare, animation, draw } from "../engine";
import type { Tool } from "./Toolbar";

export function Stage(props: { tool: Tool }) {
    let canvas!: HTMLCanvasElement;

    createEffect(
        () => deep(animation),
        (current) => draw(canvas.getContext('2d')!, current)
    )

    const handleClick = (event: MouseEvent) => {
        if (props.tool !== 'P') return;
        // CSS stretches the canvas, so convert from screen to canvas pixels.
        const rect = canvas.getBoundingClientRect();
        addSquare({
            x: (event.clientX - rect.left) * (canvas.width / rect.width),
            y: (event.clientY - rect.top) * (canvas.height / rect.height)
        });
    }

    return <canvas ref={canvas} width={800} height={450} onClick={handleClick} />
}