import assert from "node:assert/strict";
import test from "node:test";
import { getSchema } from "@tiptap/core";
import { backlogExtensions } from "../src/markdown/index.ts";
import { fitsLocalModel, localContext } from "../src/localContext.ts";

test("local questions preserve line breaks and include only selected text", () => {
  const schema = getSchema(backlogExtensions);
  const doc = schema.node("doc", null, [
    schema.node("paragraph", null, [schema.text("abc"), schema.node("hardBreak"), schema.text("def")]),
    schema.node("paragraph", null, schema.text("ghi")),
  ]);
  assert.deepEqual(localContext(doc, { from: 2, to: 6 }), { source: "Selection", context: "bc\nd" });
  assert.deepEqual(localContext(doc, { from: 2, to: 2 }), { source: "Document", context: "abc\ndef\nghi" });
});

test("the local limit includes question and context in UTF-8 bytes", () => {
  assert.ok(fitsLocalModel("文", "a".repeat(6997)));
  assert.ok(!fitsLocalModel("文", "a".repeat(6998)));
});
