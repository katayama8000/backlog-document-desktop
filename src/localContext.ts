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

const encoder = new TextEncoder();
const bytes = (text: string) => encoder.encode(text).length;
const limit = 7000;

// Prefer complete paragraphs and sentences. A long unbroken line still splits
// on Unicode code point boundaries, with no gaps between slices.
export function sections(text: string, budget: number): string[] {
  if (budget < 4) throw new Error("Please shorten your question.");
  const chunks: string[] = [];
  let start = 0;
  while (start < text.length) {
    let end = start;
    let used = 0;
    let boundary = start;
    for (const char of text.slice(start, start + budget + 1)) {
      const code = char.codePointAt(0)!;
      used += code < 128 ? 1 : code < 2048 ? 2 : code < 65536 ? 3 : 4;
      if (used > budget) break;
      end += char.length;
      if (used >= budget / 2 && /[\n。！？.!?]/.test(char)) boundary = end;
    }
    if (end < text.length && boundary > start) end = boundary;
    chunks.push(text.slice(start, end));
    start = end;
  }
  return chunks;
}

export async function askDocument(
  question: string,
  context: string,
  ask: (question: string, context: string) => Promise<string>,
  progress: (status: string) => void,
  signal: AbortSignal,
): Promise<string> {
  const budget = limit - bytes(question);
  const extract = `Keep brief notes relevant to this question: ${question}\nUse the question's language. Preserve key facts. If unrelated, say "No relevant information".`;
  let round = 0;
  while (bytes(context) > budget) {
    const parts = sections(context, limit - bytes(extract)).filter((s) => s.trim());
    if (!parts.length) throw new Error("Select some document text first.");
    const notes: string[] = [];
    for (const [index, part] of parts.entries()) {
      signal.throwIfAborted();
      progress(`${round ? "Combining notes" : "Reading section"} ${index + 1} of ${parts.length}`);
      const result = await ask(extract, part);
      // Bound intermediate answers so each round shrinks even if the model
      // repeats its input. The original document is never truncated.
      notes.push(sections(result, 1800)[0]);
    }
    context = notes.join("\n\n");
    round++;
  }
  signal.throwIfAborted();
  progress(round ? "Writing answer…" : "Thinking…");
  return ask(question, context);
}
