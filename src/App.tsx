import { createSignal } from 'solid-js';
import { Stage } from './components/Stage';
import { Timeline } from './components/Timeline';
import { Toolbar, type Tool } from './components/Toolbar';

export function App() {
  const [tool, setTool] = createSignal<Tool>('S');

  return (
    <>
      <h1>Live Animator</h1>
      <Toolbar selected={tool()} onSelect={setTool} />
      <Stage tool={tool()} />
      <Timeline />
    </>
  );
}
