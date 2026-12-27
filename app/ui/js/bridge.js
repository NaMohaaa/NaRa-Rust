// The way to the Rust side. Nothing else in the pages knows about Tauri.

const tauri = () => window.__TAURI__;

/** Runs a command of NaRa. What goes wrong is in its log already, so a page only hears `undefined`. */
export async function call(name, values = {}) {
  try {
    return await tauri().core.invoke(name, values);
  } catch (error) {
    console.warn(name, error);
    return undefined;
  }
}

/** Hears of what happens on the Rust side. */
export function on(name, work) {
  return tauri().event.listen(name, ({ payload }) => work(payload));
}
