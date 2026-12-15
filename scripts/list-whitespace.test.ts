import { run } from "./harness.ts";

run([
  ...["  ", "   "].map((indent) => ({
    name: `preserves ${indent.length} spaces before bullets under a numbered item`,
    src: `1. first\n${indent}- one\n${indent}- two\n2. second`,
    html: (html: string) => html.includes("<ol><li><p>first</p><ul>") && !html.includes("bulletIndent"),
  })),
  ...["\n", "\n\n"].map((gap) => ({
    name: `preserves ${gap.length} line breaks before fenced code in a list`,
    src: "- first" + gap + "  ```js\n  example\n  ```",
    html: (html: string) => html.includes("<li><p>first</p><pre>") && !html.includes("codeGap"),
  })),
]);
