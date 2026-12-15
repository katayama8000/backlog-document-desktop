import type { Node } from "@tiptap/pm/model";

export function localContext(doc: Node, selection: { from: number; to: number }) {
  const selected = selection.from !== selection.to;
  const from = selected ? selection.from : 0;
  const to = selected ? selection.to : doc.content.size;
  const context = doc.textBetween(from, to, "\n", (leaf) =>
    leaf.type.name === "hardBreak" ? "\n" : " ",
  );
  return { context, source: selected ? "Selection" : "Document" };
}

export function fitsLocalModel(question: string, context: string) {
  return new TextEncoder().encode(question + context).byteLength <= 7000;
}
