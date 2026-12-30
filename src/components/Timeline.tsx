import { createEffect } from 'solid-js';
import { FramerateField } from './FramerateField';
import {
  animation,
  playing,
  setAnimation,
  setPlaying,
  stepFrame,
} from '../engine';

export function Timeline() {
  createEffect(
    () => ({ on: playing(), fps: animation.fps }),
    ({ on, fps }) => {
      if (!on) return;
      const timer = setInterval(() => {
        const atEnd = animation.currentFrame === animation.numFrames;
        if (atEnd && !animation.loop) {
          setPlaying(false);
        } else {
          stepFrame(1);
        }
      }, 1000 / fps);
      return () => clearInterval(timer);
    },
  );

  return (
    <div id="timeline">
      <div id="timeline-controller">
        <button onClick={() => stepFrame(-1)}>Back Frame</button>
        <button onClick={() => setPlaying((on) => !on)}>{playing() ? "Pause" : "Play"}</button>
        <button onClick={() => stepFrame(1)}>Forward frame</button>
        <button
          class={{ selected: animation.loop }}
          onClick={() =>
            setAnimation((a) => {
              a.loop = !a.loop;
            })
          }
        >
          Loop
        </button>
        <div>
          <span>Current Frame: {animation.currentFrame}</span>
          <FramerateField
            value={animation.fps}
            onCommit={(fps) =>
              setAnimation((a) => {
                a.fps = fps;
              })
            }
          />
        </div>
      </div>
    </div>
  );
}
