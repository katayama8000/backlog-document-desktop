// Quitting waits for unsaved edits: Rust emits `quit-requested` on Cmd+Q or when the window
// closes, and quits once `finish_quit` is called (or after a timeout). See src-tauri/src/quit.rs.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

const savers = new Set<() => Promise<unknown>>();

/** Runs `save` before the app quits. Returns a function that stops doing so. */
export function saveBeforeQuit(save: () => Promise<unknown>): () => void {
  savers.add(save);
  return () => void savers.delete(save);
}

/** Runs every registered save, then quits. A failed save does not keep the app open. */
export async function quitAfterSaving(finish: () => Promise<unknown> = () => invoke("finish_quit")): Promise<void> {
  await Promise.allSettled([...savers].map((save) => save()));
  await finish();
}

export function installQuitHandler(): void {
  void listen("quit-requested", () => quitAfterSaving());
}
