import { expect, test } from "nsh/test";
import { inlineMarkdown, mathToUnicode, parseMarkdown } from "./markdown";

test("parses common Markdown blocks and inline spans", () => {
  const blocks = parseMarkdown(
    [
      "# Title",
      "",
      "Paragraph with **bold**, *em*, `code`, ~~del~~ and [link](https://example.com).",
      "",
      "- one",
      "- two",
      "",
      "> quoted",
      "",
      "| A | B |",
      "| :-- | --: |",
      "| 1 | 2 |",
      "",
      "```ts",
      "const x = 1;",
      "```",
    ].join("\n"),
  );
  expect(blocks.map((block) => block.type)).toEqual([
    "heading",
    "paragraph",
    "list",
    "blockquote",
    "table",
    "code",
  ]);
  const paragraph = blocks[1];
  expect(paragraph.type).toBe("paragraph");
  if (paragraph.type === "paragraph") {
    expect(paragraph.children.map((node) => node.type)).toEqual([
      "text",
      "strong",
      "text",
      "em",
      "text",
      "code",
      "text",
      "del",
      "text",
      "link",
      "text",
    ]);
  }
  const table = blocks[4];
  expect(table.type).toBe("table");
  if (table.type === "table") {
    expect(table.align).toEqual(["left", "right"]);
    expect(table.rows).toHaveLength(1);
  }
});

test("parses blocks and inline math", () => {
  const blocks = parseMarkdown("inline $x^2 + \\alpha$\n\n$$\n\\frac{a}{b} \\leq \\sqrt{c}\n$$");
  expect(blocks).toHaveLength(2);
  expect(blocks[0]?.type).toBe("paragraph");
  expect(blocks[1]?.type).toBe("math");
  const inline = inlineMarkdown("Use \\(E = mc^2\\) and $\\sum_{i=1}^n i$");
  expect(inline.some((node) => node.type === "math")).toBe(true);
  expect(mathToUnicode("x^2 + \\alpha")).toBe("x² + α");
  expect(mathToUnicode("\\frac{a}{b} \\leq \\sqrt{c}")).toBe("a/b ≤ √c");
  expect(mathToUnicode("\\sum_{i=1}^n i")).toBe("∑ᵢ₌₁ⁿ i");
  expect(mathToUnicode("\\mathbb{R} \\subseteq \\mathbb{C}")).toBe("ℝ ⊆ ℂ");
});

test("leaves invalid math delimiters as text", () => {
  const nodes = inlineMarkdown("price is $5 and $10");
  expect(nodes.every((node) => node.type === "text")).toBe(true);
  expect(nodes.map((node) => (node.type === "text" ? node.text : "")).join("")).toBe(
    "price is $5 and $10",
  );
});
