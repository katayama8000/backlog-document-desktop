// Quitting waits for every registered save (src/quit.ts). Run: pnpm test
import { strict as assert } from "node:assert";
import { test } from "node:test";
import { quitAfterSaving, saveBeforeQuit } from "../src/quit.ts";

test("quits after every save has finished, even when one fails", async () => {
  const log: string[] = [];
  const slow = saveBeforeQuit(async () => {
    await new Promise((resolve) => setTimeout(resolve, 20));
    log.push("slow saved");
  });
  const failing = saveBeforeQuit(async () => {
    throw new Error("disk full");
  });
  await quitAfterSaving(async () => log.push("quit"));
  assert.deepEqual(log, ["slow saved", "quit"]);
  slow();
  failing();
});

test("a removed save no longer runs", async () => {
  const log: string[] = [];
  const stop = saveBeforeQuit(async () => log.push("saved"));
  stop();
  await quitAfterSaving(async () => log.push("quit"));
  assert.deepEqual(log, ["quit"]);
});
