export function FramerateField(props: {
  value: number;
  onCommit: (framerate: number) => void;
}) {
  const commit = (input: HTMLInputElement) => {
    const next = Number(input.value);
    if (Number.isFinite(next) && next > 0) {
      props.onCommit(next);
    } else {
      // The value didn't change, so Solid won't reset the text for us.
      input.value = String(props.value);
    }
  };

  return (
    <form
      style="width: fit-content; margin-inline: auto; padding-top: 5px;"
      // Pressing Enter would otherwise reload the window and lose all state.
      onSubmit={(event) => event.preventDefault()}
    >
      <span>Framerate</span>
      <input
        type="text"
        placeholder="24"
        value={props.value}
        onChange={(event) => commit(event.currentTarget)}
      />
    </form>
  );
}
