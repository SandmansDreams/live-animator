import { For } from 'solid-js';

const TOOLS = ['S', 'P', 'L'] as const;

export type Tool = (typeof TOOLS)[number];

export function Toolbar(props: {
  selected: Tool;
  onSelect: (tool: Tool) => void;
}) {
  return (
    <div id="toolbar">
      <For each={TOOLS}>
        {(tool) => (
          <button
            class={['tool', { selected: props.selected === tool }]}
            onClick={() => props.onSelect(tool)}
          >
            {tool}
          </button>
        )}
      </For>
    </div>
  );
}
