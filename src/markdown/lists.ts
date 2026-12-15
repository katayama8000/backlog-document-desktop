// List and task items that write fenced divs inside items the way Backlog does.

import type { JSONContent, MarkdownRendererHelpers, RenderContext } from "@tiptap/core";
import { ListItem, OrderedList, TaskItem } from "@tiptap/extension-list";

const PLACEHOLDER = "BACKLOGFENCEDDIVPLACEHOLDER";

/**
 * Wraps a list item renderer so fenced divs inside list items are written the
 * way Backlog writes them:
 *
 *     - :::paragraph {}        ← div on the marker line (TipTap would insert an
 *       ⎵⎵                       empty paragraph before it)
 *       :::
 *     - [ ] text
 *
 *       :::paragraph {}        ← blank line before a nested div (TipTap uses none)
 *       :::
 *
 * Each div is swapped for a placeholder paragraph, the item is rendered by the
 * original renderer, and the placeholders are replaced with the indented div.
 */
function withFencedDivs(
  render: (node: JSONContent, h: MarkdownRendererHelpers, ctx: RenderContext) => string,
) {
  return (node: JSONContent, h: MarkdownRendererHelpers, ctx: RenderContext) => {
    let content = node.content ?? [];
    if (!content.some((c) => c.type === "fencedDiv")) return render(node, h, ctx);

    const [first, second] = content;
    if (first?.type === "paragraph" && !first.content?.length && second?.attrs?.leading) {
      content = content.slice(1);
    }
    const divs: string[] = [];
    const replaced = content.map((child) => {
      if (child.type !== "fencedDiv") return child;
      divs.push(h.renderChildren([child]));
      return {
        type: "paragraph",
        content: [{ type: "text", text: `${PLACEHOLDER}${divs.length - 1}` }],
      };
    });
    const out = render({ ...node, content: replaced }, h, ctx);
    const indent = h.indent("");
    return out.replace(new RegExp(`^(.*?)${PLACEHOLDER}(\\d+)$`, "gm"), (_, before: string, i: string) => {
      // Continuation lines line up with the content, i.e. one indent level.
      const pad = before.trim() === "" ? before : indent;
      const [head, ...rest] = divs[Number(i)].split("\n");
      return [before + head, ...rest.map((l) => pad + l)].join("\n");
    });
  };
}

// OrderedList parses its items directly, bypassing ListItem.parseMarkdown.
// Remember two-space bullets that TipTap would align to the numbered prefix.
export const BacklogOrderedList = OrderedList.extend({
  parseMarkdown(token, h) {
    const list = this.parent!(token, h);
    if ("content" in list) {
      list.content?.forEach((item, index) => {
        const raw = token.items?.[index]?.raw ?? "";
        if (item.content?.[1]?.type === "bulletList" && raw.match(/\n( +)- /)?.[1] === "  ") {
          item.attrs = { ...item.attrs, bulletIndent: "  " };
        }
      });
    }
    return list;
  },
});

export const BacklogListItem = ListItem.extend({
  addAttributes() {
    return {
      ...this.parent?.(),
      bulletIndent: { default: null, rendered: false },
      codeGap: { default: null, rendered: false },
    };
  },

  parseMarkdown(token, h) {
    const item = this.parent!(token, h);
    if ("content" in item && item.content?.[1]?.type === "codeBlock" && /\n\n +```/.test(token.raw ?? "")) {
      return { ...item, attrs: { ...item.attrs, codeGap: "\n" } };
    }
    return item;
  },

  renderMarkdown(node, h, ctx) {
    const render = withFencedDivs((n, hh, c) => this.parent!(n, hh, c));
    const [first, nested] = node.content ?? [];
    // Render only the nested bullets with their original indentation. Leave
    // unrelated blocks and the ordered marker to the standard renderer.
    if (
      ctx.parentType === "orderedList" && node.attrs?.bulletIndent &&
      node.content?.length === 2 && nested.type === "bulletList"
    ) {
      const head = render({ ...node, content: [first] }, h, ctx);
      const bullets = h.renderChild?.(nested, 1) ?? h.renderChildren([nested]);
      return [head, ...bullets.split("\n").map((line) => node.attrs!.bulletIndent + line)].join("\n");
    }
    const out = render(node, h, ctx);
    if (node.attrs?.codeGap && nested?.type === "codeBlock") {
      return out.replace(/\n(?= +```)/, node.attrs.codeGap + "\n");
    }
    return out;
  },
});

/** TaskItem that writes fenced divs inside task items like Backlog does. */
export const BacklogTaskItem = TaskItem.extend({
  renderMarkdown(node, h, ctx) {
    return withFencedDivs((n, hh, c) => this.parent!(n, hh, c))(node, h, ctx);
  },
}).configure({ nested: true });
