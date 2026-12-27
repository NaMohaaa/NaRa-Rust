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

/** What came before the page was made, in its order. `null` once it is. */
let early = [];

/** Hears of what happens on the Rust side. */
export function on(name, work) {
  return tauri().event.listen(name, ({ payload }) => (early ? early.push(() => work(payload)) : work(payload)));
}

/** The page is there: from now on everything is heard at once. */
export function hear() {
  const all = early;
  early = null;
  for (const work of all) work();
}
