import assert from "node:assert/strict";
import test from "node:test";
import { getSchema } from "@tiptap/core";
import { backlogExtensions } from "../src/markdown/index.ts";
import { askDocument, sections, localContext } from "../src/localContext.ts";

test("local questions preserve line breaks and include only selected text", () => {
  const schema = getSchema(backlogExtensions);
  const doc = schema.node("doc", null, [
    schema.node("paragraph", null, [schema.text("abc"), schema.node("hardBreak"), schema.text("def")]),
    schema.node("paragraph", null, schema.text("ghi")),
  ]);
  assert.deepEqual(localContext(doc, { from: 2, to: 6 }), { source: "Selection", context: "bc\nd" });
  assert.deepEqual(localContext(doc, { from: 2, to: 2 }), { source: "Document", context: "abc\ndef\nghi" });
});

test("a one-letter question works across long Japanese documents", async () => {
  const text = "日本語の段落です。🌸\n".repeat(900) + "最後の行";
  const inputs: string[] = [];
  const status: string[] = [];
  const answer = await askDocument("A", text, async (q, part) => {
    assert.ok(Buffer.byteLength(q + part) <= 7000);
    if (q === "A") return part;
    inputs.push(part);
    return part.includes("最後の行") ? "末尾" : "要約";
  }, (s) => status.push(s), new AbortController().signal);
  assert.equal(inputs.join(""), text);
  assert.ok(status.length > 2);
  assert.match(answer, /末尾/);
});

test("UTF-8 splits preserve unbroken emoji and fit the budget", () => {
  assert.deepEqual(sections("🌸🌸文", 7), ["🌸", "🌸文"]);
});

test("short documents take one call and stopping prevents later sections", async () => {
  const controller = new AbortController();
  const run = (text: string) => askDocument("A", text, async (q, part) => {
    if (q !== "A") controller.abort();
    return part;
  }, () => {}, controller.signal);
  assert.equal(await run("a".repeat(6999)), "a".repeat(6999));
  await assert.rejects(run("a".repeat(7000)), { name: "AbortError" });
});
