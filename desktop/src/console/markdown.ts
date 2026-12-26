/** Dependency-free Markdown + TeX-to-Unicode parsing for Thread content. */

export type MarkdownInline =
  | { type: "text"; text: string }
  | { type: "strong"; children: MarkdownInline[] }
  | { type: "em"; children: MarkdownInline[] }
  | { type: "del"; children: MarkdownInline[] }
  | { type: "code"; text: string }
  | { type: "link"; href: string; children: MarkdownInline[] }
  | { type: "math"; text: string; display?: boolean }
  | { type: "break" };

export type MarkdownAlign = "left" | "center" | "right" | null;

export type MarkdownBlock =
  | { type: "heading"; level: number; children: MarkdownInline[] }
  | { type: "paragraph"; children: MarkdownInline[] }
  | { type: "code"; lang: string; text: string }
  | { type: "math"; text: string }
  | { type: "blockquote"; children: MarkdownBlock[] }
  | { type: "list"; ordered: boolean; start: number; items: MarkdownBlock[][] }
  | { type: "hr" }
  | {
      type: "table";
      align: MarkdownAlign[];
      header: MarkdownInline[][];
      rows: MarkdownInline[][][];
    };

const ESCAPABLE = /[\\`*_{}\[\]()#+\-.!|>~$]/;
const FENCE = /^ {0,3}(`{3,}|~{3,})(.*)$/;
const HEADING = /^ {0,3}(#{1,6})(?:[ \t]+(.*)|$)/;
const LIST_MARKER = /^(\s*)([-*+]|\d+[.)])\s+(.*)$/;
const BLOCKQUOTE = /^ {0,3}>/;
const HR = /^ {0,3}((\*\s*){3,}|(-\s*){3,}|(_\s*){3,})$/;
const SETEXT = /^ {0,3}(=+|-+)\s*$/;

function isEscaped(text: string, index: number): boolean {
  let slashes = 0;
  for (let i = index - 1; i >= 0 && text[i] === "\\"; i -= 1) slashes += 1;
  return slashes % 2 === 1;
}

function isBlockStart(lines: string[], index: number): boolean {
  const line = lines[index];
  if (!line.trim()) return true;
  if (FENCE.test(line) || HEADING.test(line) || HR.test(line) || BLOCKQUOTE.test(line)) {
    return true;
  }
  if (LIST_MARKER.test(line)) return true;
  if (line.trim().startsWith("$$") || line.trim().startsWith("\\[")) return true;
  if (
    line.includes("|") &&
    index + 1 < lines.length &&
    isTableDelimiter(lines[index + 1])
  ) {
    return true;
  }
  return false;
}

function splitTableRow(line: string): string[] {
  let text = line.trim();
  if (text.startsWith("|")) text = text.slice(1);
  if (text.endsWith("|") && !isEscaped(text, text.length - 1)) {
    text = text.slice(0, -1);
  }
  const cells: string[] = [];
  let current = "";
  for (let i = 0; i < text.length; i += 1) {
    const char = text[i];
    if (char === "\\" && i + 1 < text.length) {
      current += char + text[i + 1];
      i += 1;
      continue;
    }
    if (char === "|" && !isEscaped(text, i)) {
      cells.push(current.trim());
      current = "";
      continue;
    }
    current += char;
  }
  cells.push(current.trim());
  return cells;
}

function isTableDelimiter(line: string): boolean {
  if (!line.includes("|")) return false;
  const cells = splitTableRow(line);
  return (
    cells.length > 0 &&
    cells.every((cell) => /^:?-+:?$/.test(cell.trim()))
  );
}

function tableAlignments(line: string, count: number): MarkdownAlign[] {
  const cells = splitTableRow(line);
  const out: MarkdownAlign[] = [];
  for (let i = 0; i < count; i += 1) {
    const cell = (cells[i] ?? "").trim();
    const left = cell.startsWith(":");
    const right = cell.endsWith(":");
    out.push(left && right ? "center" : right ? "right" : left ? "left" : null);
  }
  return out;
}

function parseBlocks(lines: string[]): MarkdownBlock[] {
  const blocks: MarkdownBlock[] = [];
  let i = 0;
  while (i < lines.length) {
    const line = lines[i];
    if (!line.trim()) {
      i += 1;
      continue;
    }

    const fence = FENCE.exec(line);
    if (fence) {
      const marker = fence[1];
      const char = marker[0];
      const length = marker.length;
      const info = fence[2].trim();
      const lang = info.split(/\s+/)[0] ?? "";
      i += 1;
      const code: string[] = [];
      const closePattern = new RegExp(`^ {0,3}${char === "`" ? "`" : "~"}{${length},}\\s*$`);
      while (i < lines.length) {
        if (closePattern.test(lines[i])) {
          i += 1;
          break;
        }
        code.push(lines[i]);
        i += 1;
      }
      blocks.push({ type: "code", lang, text: code.join("\n") });
      continue;
    }

    const trimmed = line.trim();
    if (trimmed.startsWith("$$")) {
      const rest = trimmed.slice(2);
      if (rest.endsWith("$$") && rest.length >= 2) {
        blocks.push({ type: "math", text: rest.slice(0, -2).trim() });
        i += 1;
        continue;
      }
      const math: string[] = [];
      if (rest) math.push(rest);
      i += 1;
      while (i < lines.length) {
        const current = lines[i].trim();
        if (current.endsWith("$$")) {
          const before = current.slice(0, -2);
          if (before) math.push(before);
          i += 1;
          break;
        }
        math.push(lines[i]);
        i += 1;
      }
      blocks.push({ type: "math", text: math.join("\n").trim() });
      continue;
    }
    if (trimmed.startsWith("\\[")) {
      const rest = trimmed.slice(2);
      if (rest.endsWith("\\]") && rest.length >= 2) {
        blocks.push({ type: "math", text: rest.slice(0, -2).trim() });
        i += 1;
        continue;
      }
      const math: string[] = [];
      if (rest) math.push(rest);
      i += 1;
      while (i < lines.length) {
        const current = lines[i].trim();
        if (current.endsWith("\\]")) {
          const before = current.slice(0, -2);
          if (before) math.push(before);
          i += 1;
          break;
        }
        math.push(lines[i]);
        i += 1;
      }
      blocks.push({ type: "math", text: math.join("\n").trim() });
      continue;
    }

    const heading = HEADING.exec(line);
    if (heading) {
      const text = (heading[2] ?? "").replace(/\s+#+\s*$/, "").trim();
      blocks.push({
        type: "heading",
        level: heading[1].length,
        children: inlineMarkdown(text),
      });
      i += 1;
      continue;
    }

    if (i + 1 < lines.length && SETEXT.test(lines[i + 1]) && !LIST_MARKER.test(line)) {
      const level = lines[i + 1].trim().startsWith("=") ? 1 : 2;
      blocks.push({ type: "heading", level, children: inlineMarkdown(line.trim()) });
      i += 2;
      continue;
    }

    if (HR.test(line)) {
      blocks.push({ type: "hr" });
      i += 1;
      continue;
    }

    if (BLOCKQUOTE.test(line)) {
      const inner: string[] = [];
      while (i < lines.length) {
        if (BLOCKQUOTE.test(lines[i])) {
          inner.push(lines[i].replace(/^ {0,3}> ?/, ""));
          i += 1;
          continue;
        }
        if (!lines[i].trim() && i + 1 < lines.length && BLOCKQUOTE.test(lines[i + 1])) {
          inner.push("");
          i += 1;
          continue;
        }
        break;
      }
      blocks.push({ type: "blockquote", children: parseBlocks(inner) });
      continue;
    }

    const listMatch = LIST_MARKER.exec(line);
    if (listMatch) {
      const baseIndent = listMatch[1].length;
      const ordered = /\d/.test(listMatch[2]);
      const startMatch = /^(\d+)/.exec(listMatch[2]);
      const start = ordered && startMatch ? Number(startMatch[1]) || 1 : 1;
      const rawItems: string[][] = [];
      let current: string[] | null = null;
      while (i < lines.length) {
        const currentLine = lines[i];
        if (!currentLine.trim()) {
          let next = i + 1;
          while (next < lines.length && !lines[next].trim()) next += 1;
          if (next < lines.length) {
            const nextMarker = LIST_MARKER.exec(lines[next]);
            const nextIndent = /^(\s*)/.exec(lines[next])?.[1].length ?? 0;
            if (
              nextIndent > baseIndent ||
              (nextMarker &&
                nextIndent === baseIndent &&
                Boolean(/\d/.test(nextMarker[2])) === ordered)
            ) {
              if (current) current.push("");
              i += 1;
              continue;
            }
          }
          break;
        }
        const marker = LIST_MARKER.exec(currentLine);
        if (marker) {
          const indent = marker[1].length;
          if (indent === baseIndent) {
            if (Boolean(/\d/.test(marker[2])) !== ordered) break;
            if (current) rawItems.push(current);
            current = [marker[3]];
            i += 1;
            continue;
          }
          if (indent > baseIndent && current) {
            current.push(currentLine.slice(Math.min(baseIndent, currentLine.length)));
            i += 1;
            continue;
          }
        }
        if (current) {
          const indent = /^(\s*)/.exec(currentLine)?.[1].length ?? 0;
          if (indent > baseIndent) {
            current.push(currentLine.slice(Math.min(baseIndent + 2, currentLine.length)));
            i += 1;
            continue;
          }
          if (indent === baseIndent && !marker) {
            current.push(currentLine);
            i += 1;
            continue;
          }
        }
        break;
      }
      if (current) rawItems.push(current);
      const items = rawItems.map((itemLines) => {
        const copy = [...itemLines];
        if (copy.length > 0) {
          copy[0] = copy[0].replace(/^\[( |x|X)\]\s+/, (_match, mark: string) =>
            mark.toLowerCase() === "x" ? "☑ " : "☐ ",
          );
        }
        return parseBlocks(copy);
      });
      blocks.push({ type: "list", ordered, start, items });
      continue;
    }

    if (
      line.includes("|") &&
      i + 1 < lines.length &&
      isTableDelimiter(lines[i + 1])
    ) {
      const header = splitTableRow(line);
      const align = tableAlignments(lines[i + 1], header.length);
      i += 2;
      const rows: MarkdownInline[][][] = [];
      while (i < lines.length && lines[i].trim() && lines[i].includes("|")) {
        const cells = splitTableRow(lines[i]);
        while (cells.length < header.length) cells.push("");
        rows.push(cells.slice(0, header.length).map(inlineMarkdown));
        i += 1;
      }
      blocks.push({
        type: "table",
        align,
        header: header.map(inlineMarkdown),
        rows,
      });
      continue;
    }

    const paragraph = [line];
    i += 1;
    while (i < lines.length && !isBlockStart(lines, i)) {
      paragraph.push(lines[i]);
      i += 1;
    }
    blocks.push({ type: "paragraph", children: inlineMarkdown(paragraph.join("\n")) });
  }
  return blocks;
}

function findDelimiter(text: string, marker: string, from: number): number {
  let index = text.indexOf(marker, from);
  while (index !== -1) {
    if (!isEscaped(text, index)) {
      if (
        marker.length === 1 &&
        (text[index - 1] === marker || text[index + 1] === marker)
      ) {
        index = text.indexOf(marker, index + 1);
        continue;
      }
      return index;
    }
    index = text.indexOf(marker, index + 1);
  }
  return -1;
}

function findMathDollar(text: string, from: number): number {
  for (let i = from; i < text.length; i += 1) {
    if (text[i] === "\n") return -1;
    if (text[i] === "$" && !isEscaped(text, i)) return i;
  }
  return -1;
}

function safeHref(raw: string): string | null {
  let href = raw.trim();
  if (href.startsWith("<") && href.endsWith(">")) href = href.slice(1, -1);
  href = href.split(/\s+/)[0] ?? "";
  if (!href) return null;
  if (/^(?:https?:|mailto:|tel:)/i.test(href)) return href;
  if (href.startsWith("/") || href.startsWith("#")) return href;
  return null;
}

function parseLinkAt(
  text: string,
  start: number,
): { node: MarkdownInline; next: number } | null {
  let index = start;
  const image = text[index] === "!" && text[index + 1] === "[";
  if (image) index += 1;
  if (text[index] !== "[") return null;
  index += 1;
  const labelStart = index;
  let depth = 1;
  while (index < text.length) {
    const char = text[index];
    if (char === "\\" && index + 1 < text.length) {
      index += 2;
      continue;
    }
    if (char === "[") depth += 1;
    if (char === "]") {
      depth -= 1;
      if (depth === 0) break;
    }
    index += 1;
  }
  if (index >= text.length || text[index] !== "]") return null;
  const label = text.slice(labelStart, index);
  index += 1;
  if (text[index] !== "(") return null;
  index += 1;
  const destStart = index;
  let parens = 1;
  while (index < text.length) {
    const char = text[index];
    if (char === "\\" && index + 1 < text.length) {
      index += 2;
      continue;
    }
    if (char === "(") parens += 1;
    if (char === ")") {
      parens -= 1;
      if (parens === 0) break;
    }
    index += 1;
  }
  if (index >= text.length || text[index] !== ")") return null;
  const rawDest = text.slice(destStart, index);
  const href = safeHref(rawDest);
  const next = index + 1;
  const children = image
    ? [{ type: "text" as const, text: label || "image" }]
    : inlineMarkdown(label);
  if (!href) {
    return { node: { type: "text", text: `[${label}](${rawDest})` }, next };
  }
  return { node: { type: "link", href, children }, next };
}

function parseInline(text: string): MarkdownInline[] {
  const out: MarkdownInline[] = [];
  let buffer = "";
  const flush = () => {
    if (buffer) {
      out.push({ type: "text", text: buffer });
      buffer = "";
    }
  };
  let i = 0;
  while (i < text.length) {
    const char = text[i];

    if (char === "\\") {
      if (text.startsWith("\\(", i)) {
        const close = text.indexOf("\\)", i + 2);
        if (close !== -1) {
          flush();
          out.push({ type: "math", text: text.slice(i + 2, close) });
          i = close + 2;
          continue;
        }
      }
      if (text.startsWith("\\[", i)) {
        const close = text.indexOf("\\]", i + 2);
        if (close !== -1) {
          flush();
          out.push({ type: "math", text: text.slice(i + 2, close), display: true });
          i = close + 2;
          continue;
        }
      }
      const next = text[i + 1];
      if (next === "\n") {
        flush();
        out.push({ type: "break" });
        i += 2;
        continue;
      }
      if (next && ESCAPABLE.test(next)) {
        buffer += next;
        i += 2;
        continue;
      }
    }

    if (char === "`") {
      let run = 1;
      while (text[i + run] === "`") run += 1;
      const marker = "`".repeat(run);
      const close = text.indexOf(marker, i + run);
      if (close !== -1) {
        flush();
        let code = text.slice(i + run, close).replace(/\n/g, " ");
        if (code.length >= 2 && code.startsWith(" ") && code.endsWith(" ") && code.trim()) {
          code = code.slice(1, -1);
        }
        out.push({ type: "code", text: code });
        i = close + run;
        continue;
      }
      buffer += marker;
      i += run;
      continue;
    }

    if (char === "$") {
      if (text.startsWith("$$", i)) {
        const close = text.indexOf("$$", i + 2);
        if (close !== -1 && close > i + 2) {
          flush();
          out.push({ type: "math", text: text.slice(i + 2, close).trim(), display: true });
          i = close + 2;
          continue;
        }
      } else if (!/\s/.test(text[i + 1] ?? "")) {
        const close = findMathDollar(text, i + 1);
        if (close !== -1 && close > i + 1 && !/\s/.test(text[close - 1])) {
          flush();
          out.push({ type: "math", text: text.slice(i + 1, close) });
          i = close + 1;
          continue;
        }
      }
    }

    if (char === "!" && text[i + 1] === "[") {
      const link = parseLinkAt(text, i);
      if (link) {
        flush();
        out.push(link.node);
        i = link.next;
        continue;
      }
    }

    if (char === "[") {
      const link = parseLinkAt(text, i);
      if (link) {
        flush();
        out.push(link.node);
        i = link.next;
        continue;
      }
    }

    if (char === "<") {
      const match = /^<((?:https?:\/\/|mailto:)[^>\s]+)>/.exec(text.slice(i));
      if (match) {
        flush();
        out.push({
          type: "link",
          href: match[1],
          children: [{ type: "text", text: match[1] }],
        });
        i += match[0].length;
        continue;
      }
    }

    if (text.startsWith("**", i) || text.startsWith("__", i)) {
      const marker = text.slice(i, i + 2);
      const close = findDelimiter(text, marker, i + 2);
      if (close !== -1 && close > i + 2 && !/\s/.test(text[i + 2])) {
        flush();
        out.push({ type: "strong", children: parseInline(text.slice(i + 2, close)) });
        i = close + 2;
        continue;
      }
    }

    if (text.startsWith("~~", i)) {
      const close = findDelimiter(text, "~~", i + 2);
      if (close !== -1 && close > i + 2) {
        flush();
        out.push({ type: "del", children: parseInline(text.slice(i + 2, close)) });
        i = close + 2;
        continue;
      }
    }

    if (char === "*" || char === "_") {
      if (char === "_" && i > 0 && /[A-Za-z0-9]/.test(text[i - 1] ?? "")) {
        buffer += char;
        i += 1;
        continue;
      }
      if (i + 1 < text.length && !/\s/.test(text[i + 1])) {
        const close = findDelimiter(text, char, i + 1);
        if (close !== -1 && close > i + 1 && !/\s/.test(text[close - 1])) {
          flush();
          out.push({ type: "em", children: parseInline(text.slice(i + 1, close)) });
          i = close + 1;
          continue;
        }
      }
    }

    if (char === "\n") {
      if (buffer.endsWith("  ")) {
        buffer = buffer.slice(0, -2);
        flush();
        out.push({ type: "break" });
        i += 1;
        continue;
      }
      buffer += "\n";
      i += 1;
      continue;
    }

    buffer += char;
    i += 1;
  }
  flush();
  return out;
}

export function inlineMarkdown(text: string): MarkdownInline[] {
  return parseInline(text);
}

export function parseMarkdown(source: string): MarkdownBlock[] {
  return parseBlocks(source.replace(/\r\n?/g, "\n").split("\n"));
}

/* --------------------------------------------------------------------------
 * A lightweight TeX-to-Unicode converter. It covers the common math
 * notation used in AI answers (Greek/operators/relations, fractions, roots,
 * superscripts/subscripts, matrices and common functions) without a full
 * TeX layout engine.
 * ------------------------------------------------------------------------ */

const SYMBOLS: Record<string, string> = {
  alpha: "α", beta: "β", gamma: "γ", delta: "δ", epsilon: "ε", varepsilon: "ε",
  zeta: "ζ", eta: "η", theta: "θ", vartheta: "ϑ", iota: "ι", kappa: "κ",
  lambda: "λ", mu: "μ", nu: "ν", xi: "ξ", omicron: "ο", pi: "π", varpi: "ϖ",
  rho: "ρ", varrho: "ϱ", sigma: "σ", varsigma: "ς", tau: "τ", upsilon: "υ",
  phi: "φ", varphi: "φ", chi: "χ", psi: "ψ", omega: "ω",
  Gamma: "Γ", Delta: "Δ", Theta: "Θ", Lambda: "Λ", Xi: "Ξ", Pi: "Π",
  Sigma: "Σ", Upsilon: "Υ", Phi: "Φ", Psi: "Ψ", Omega: "Ω",
  cdot: "·", times: "×", div: "÷", pm: "±", mp: "∓", ast: "∗", star: "⋆",
  le: "≤", leq: "≤", ge: "≥", geq: "≥", neq: "≠", ne: "≠", approx: "≈",
  equiv: "≡", sim: "∼", simeq: "≃", cong: "≅", propto: "∝", ll: "≪", gg: "≫",
  infty: "∞", partial: "∂", nabla: "∇", sum: "∑", prod: "∏", int: "∫",
  oint: "∮", in: "∈", notin: "∉", ni: "∋", subset: "⊂", subseteq: "⊆",
  supset: "⊃", supseteq: "⊇", cup: "∪", cap: "∩", setminus: "∖",
  emptyset: "∅", varnothing: "∅", forall: "∀", exists: "∃", nexists: "∄",
  land: "∧", wedge: "∧", lor: "∨", vee: "∨", neg: "¬", lnot: "¬",
  implies: "⟹", iff: "⟺", to: "→", rightarrow: "→", leftarrow: "←",
  leftrightarrow: "↔", Rightarrow: "⇒", Leftarrow: "⇐",
  Leftrightarrow: "⇔", mapsto: "↦", uparrow: "↑", downarrow: "↓",
  ldots: "…", cdots: "⋯", dots: "…", vdots: "⋮", ddots: "⋱",
  angle: "∠", perp: "⊥", parallel: "∥", triangle: "△", square: "□",
  deg: "°", prime: "′", circ: "∘", hbar: "ℏ", ell: "ℓ", Re: "ℜ", Im: "ℑ",
  aleph: "ℵ", langle: "⟨", rangle: "⟩", lceil: "⌈", rceil: "⌉",
  lfloor: "⌊", rfloor: "⌋", lbrace: "{", rbrace: "}", vert: "|", Vert: "‖",
  mid: "|", backslash: "\\", therefore: "∴", because: "∵",
};

const FUNCTIONS = [
  "sin", "cos", "tan", "cot", "sec", "csc", "arcsin", "arccos", "arctan",
  "sinh", "cosh", "tanh", "log", "ln", "lg", "lim", "max", "min", "sup",
  "inf", "exp", "det", "gcd", "lcm", "mod", "bmod", "arg", "deg", "dim",
  "ker", "Pr", "rank", "tr",
];

const SUPERSCRIPT: Record<string, string> = {
  "0": "⁰", "1": "¹", "2": "²", "3": "³", "4": "⁴", "5": "⁵", "6": "⁶",
  "7": "⁷", "8": "⁸", "9": "⁹", "+": "⁺", "-": "⁻", "=": "⁼", "(": "⁽",
  ")": "⁾", n: "ⁿ", i: "ⁱ", a: "ᵃ", b: "ᵇ", c: "ᶜ", d: "ᵈ", e: "ᵉ",
  f: "ᶠ", g: "ᵍ", h: "ʰ", j: "ʲ", k: "ᵏ", l: "ˡ", m: "ᵐ", o: "ᵒ",
  p: "ᵖ", r: "ʳ", s: "ˢ", t: "ᵗ", u: "ᵘ", v: "ᵛ", w: "ʷ", x: "ˣ",
  y: "ʸ", z: "ᶻ",
};

const SUBSCRIPT: Record<string, string> = {
  "0": "₀", "1": "₁", "2": "₂", "3": "₃", "4": "₄", "5": "₅", "6": "₆",
  "7": "₇", "8": "₈", "9": "₉", "+": "₊", "-": "₋", "=": "₌", "(": "₍",
  ")": "₎", a: "ₐ", e: "ₑ", h: "ₕ", i: "ᵢ", j: "ⱼ", k: "ₖ", l: "ₗ",
  m: "ₘ", n: "ₙ", o: "ₒ", p: "ₚ", r: "ᵣ", s: "ₛ", t: "ₜ", u: "ᵤ",
  v: "ᵥ", x: "ₓ",
};

const BLACKBOARD: Record<string, string> = {
  A: "𝔸", B: "𝔹", C: "ℂ", D: "𝔻", E: "𝔼", F: "𝔽", G: "𝔾", H: "ℍ", I: "𝕀",
  J: "𝕁", K: "𝕂", L: "𝕃", M: "𝕄", N: "ℕ", O: "𝕆", P: "ℙ", Q: "ℚ", R: "ℝ",
  S: "𝕊", T: "𝕋", U: "𝕌", V: "𝕍", W: "𝕎", X: "𝕏", Y: "𝕐", Z: "ℤ",
};

function readGroup(tex: string, index: number): { content: string; next: number } {
  let i = index;
  while (i < tex.length && /\s/.test(tex[i])) i += 1;
  if (tex[i] === "{") {
    let depth = 1;
    i += 1;
    const start = i;
    while (i < tex.length && depth > 0) {
      if (tex[i] === "\\" && i + 1 < tex.length) {
        i += 2;
        continue;
      }
      if (tex[i] === "{") depth += 1;
      else if (tex[i] === "}") depth -= 1;
      i += 1;
    }
    return { content: tex.slice(start, depth === 0 ? i - 1 : i), next: i };
  }
  if (i >= tex.length) return { content: "", next: i };
  if (tex[i] === "\\") {
    const match = /^\\[A-Za-z]+/.exec(tex.slice(i));
    if (match) return { content: match[0], next: i + match[0].length };
  }
  return { content: tex[i], next: i + 1 };
}

function mapScript(content: string, table: Record<string, string>): string {
  const chars = [...content];
  const mapped = chars.map((char) => table[char] ?? null);
  if (mapped.every((item) => item !== null)) return mapped.join("");
  return "";
}

function parseMatrixEnv(name: string): { open: string; close: string } | null {
  if (!/(matrix|array|cases|aligned|align)/.test(name)) return null;
  if (name.startsWith("p") || name === "cases" || name === "aligned" || name === "align") {
    return { open: "(", close: ")" };
  }
  if (name.startsWith("b")) return { open: "[", close: "]" };
  if (name.startsWith("v")) return { open: "|", close: "|" };
  if (name.startsWith("B")) return { open: "{", close: "}" };
  return { open: "", close: "" };
}

export function mathToUnicode(tex: string): string {
  let out = "";
  let i = 0;
  while (i < tex.length) {
    const char = tex[i];
    if (char === "\\") {
      const next = tex[i + 1];
      if (next === undefined) break;
      if (next === "\\") {
        out += "\n";
        i += 2;
        continue;
      }
      if (!/[A-Za-z]/.test(next)) {
        if (next === "," || next === ";" || next === ":" || next === " " || next === "!" || next === ">") {
          if (next === "," || next === ";" || next === ":" || next === " " || next === ">") out += " ";
          i += 2;
          continue;
        }
        if (next === "{" || next === "}" || next === "%" || next === "$" || next === "_" || next === "&" || next === "#") {
          out += next;
          i += 2;
          continue;
        }
        out += next;
        i += 2;
        continue;
      }
      const commandMatch = /^\\([A-Za-z]+)/.exec(tex.slice(i));
      const command = commandMatch ? commandMatch[1] : next;
      i += 1 + command.length;
      if (command === "frac" || command === "dfrac" || command === "tfrac") {
        const numerator = readGroup(tex, i);
        const denominator = readGroup(tex, numerator.next);
        i = denominator.next;
        const a = mathToUnicode(numerator.content);
        const b = mathToUnicode(denominator.content);
        out += a.length <= 1 && b.length <= 1 ? `${a}/${b}` : `(${a})/(${b})`;
        continue;
      }
      if (command === "sqrt") {
        let root = "";
        let cursor = i;
        while (cursor < tex.length && /\s/.test(tex[cursor])) cursor += 1;
        if (tex[cursor] === "[") {
          const end = tex.indexOf("]", cursor + 1);
          if (end !== -1) {
            root = mathToUnicode(tex.slice(cursor + 1, end));
            cursor = end + 1;
          }
        }
        const group = readGroup(tex, cursor);
        i = group.next;
        const body = mathToUnicode(group.content);
        out += `${root ? (SUPERSCRIPT[root[0]] ?? root) : ""}√${body.length <= 1 ? body : `(${body})`}`;
        continue;
      }
      if (command === "text" || command === "textrm" || command === "mathrm" || command === "mathbf" || command === "mathit" || command === "mathbb" || command === "mathcal" || command === "operatorname") {
        const group = readGroup(tex, i);
        i = group.next;
        if (command === "mathbb") {
          out += [...group.content].map((letter) => BLACKBOARD[letter] ?? letter).join("");
        } else if (command === "text" || command === "textrm" || command === "operatorname") {
          out += group.content.replace(/\\ /g, " ");
        } else {
          out += mathToUnicode(group.content);
        }
        continue;
      }
      if (command === "begin" || command === "end") {
        const env = readGroup(tex, i);
        i = env.next;
        const delimiters = parseMatrixEnv(env.content);
        if (delimiters) out += command === "begin" ? delimiters.open : delimiters.close;
        continue;
      }
      if (command === "left" || command === "right" || command === "big" || command === "Big" || command === "bigg" || command === "Bigg") {
        while (i < tex.length && /\s/.test(tex[i])) i += 1;
        if (tex[i] === ".") {
          i += 1;
        } else if (tex[i] === "\\") {
          const nextCommand = /^\\([A-Za-z]+)/.exec(tex.slice(i));
          if (nextCommand) {
            out += SYMBOLS[nextCommand[1]] ?? "";
            i += nextCommand[0].length;
          }
        } else if (i < tex.length) {
          out += tex[i];
          i += 1;
        }
        continue;
      }
      if (command === "quad" || command === "qquad") {
        out += "  ";
        continue;
      }
      if (FUNCTIONS.includes(command)) {
        out += command;
        continue;
      }
      if (SYMBOLS[command] !== undefined) {
        out += SYMBOLS[command];
        continue;
      }
      out += command;
      continue;
    }

    if (char === "^" || char === "_") {
      const group = readGroup(tex, i + 1);
      i = group.next;
      const content = mathToUnicode(group.content);
      const table = char === "^" ? SUPERSCRIPT : SUBSCRIPT;
      const mapped = mapScript(content, table);
      if (mapped) {
        out += mapped;
      } else if (char === "^") {
        out += content.length <= 1 ? `^${content}` : `^(${content})`;
      } else {
        out += content.length <= 1 ? `_${content}` : `_(${content})`;
      }
      continue;
    }

    if (char === "{" || char === "}") {
      i += 1;
      continue;
    }
    if (char === "&") {
      out += "  ";
      i += 1;
      continue;
    }
    if (char === "~") {
      out += " ";
      i += 1;
      continue;
    }
    out += char;
    i += 1;
  }
  return out;
}
