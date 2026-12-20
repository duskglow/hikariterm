// A small Markdown parser for assistant answers. It produces plain data that
// the renderer turns into React elements, so model output never becomes raw
// HTML. Covers what answers use: fenced code, headings, lists, quotes,
// paragraphs, and inline code/bold/italic/links. An unterminated code fence
// (while streaming) is treated as code up to the end.

export type Block =
  | { kind: "code"; lang: string; text: string; closed: boolean }
  | { kind: "heading"; level: number; text: string }
  | { kind: "list"; ordered: boolean; items: string[] }
  | { kind: "quote"; text: string }
  | { kind: "para"; text: string };

export type Inline =
  | { kind: "text"; text: string }
  | { kind: "code"; text: string }
  | { kind: "bold"; children: Inline[] }
  | { kind: "italic"; children: Inline[] }
  | { kind: "link"; text: string; href: string };

const FENCE = /^ {0,3}(`{3,}|~{3,})\s*([\w+#.-]*)\s*$/;
const HEADING = /^ {0,3}(#{1,6})\s+(.+)$/;
const LIST_ITEM = /^(\s*)([-*+]|\d{1,3}[.)])\s+(.*)$/;
const QUOTE = /^ {0,3}>\s?(.*)$/;
const MAX_INLINE_DEPTH = 8;

function stripHeadingTrailingHashes(s: string): string {
  let end = s.length;
  while (end > 0 && (s[end - 1] === " " || s[end - 1] === "\t")) end--;
  let hashEnd = end;
  while (hashEnd > 0 && s[hashEnd - 1] === "#") hashEnd--;
  if (hashEnd === 0) return "";
  if (hashEnd < end && (s[hashEnd - 1] === " " || s[hashEnd - 1] === "\t")) {
    end = hashEnd;
    while (end > 0 && (s[end - 1] === " " || s[end - 1] === "\t")) end--;
  }
  return s.slice(0, end);
}

function isClosingFence(line: string, markerChar: string, minLen: number): boolean {
  let i = 0;
  while (i < line.length && i < 3 && line[i] === " ") i++;
  if (i < line.length && line[i] === " ") return false;
  let count = 0;
  while (i < line.length && line[i] === markerChar) {
    count++;
    i++;
  }
  if (count < minLen) return false;
  while (i < line.length) {
    if (line[i] !== " " && line[i] !== "\t") return false;
    i++;
  }
  return true;
}

export function parseBlocks(md: string): Block[] {
  const lines = md.replace(/\r\n?/g, "\n").split("\n");
  const blocks: Block[] = [];
  let para: string[] = [];
  const flushPara = () => {
    if (para.length) blocks.push({ kind: "para", text: para.join(" ") });
    para = [];
  };

  for (let i = 0; i < lines.length; i++) {
    const line = lines[i];
    const fence = FENCE.exec(line);
    if (fence) {
      flushPara();
      const marker = fence[1];
      const body: string[] = [];
      let closed = false;
      for (i++; i < lines.length; i++) {
        if (isClosingFence(lines[i], marker[0], marker.length)) {
          closed = true;
          break;
        }
        body.push(lines[i]);
      }
      blocks.push({ kind: "code", lang: fence[2].toLowerCase(), text: body.join("\n"), closed });
      continue;
    }
    const heading = HEADING.exec(line);
    if (heading) {
      flushPara();
      blocks.push({
        kind: "heading",
        level: heading[1].length,
        text: stripHeadingTrailingHashes(heading[2]),
      });
      continue;
    }
    const item = LIST_ITEM.exec(line);
    if (item) {
      flushPara();
      const ordered = /\d/.test(item[2]);
      const items = [item[3]];
      // Following items of the same kind, and indented continuation lines.
      for (i++; i < lines.length; i++) {
        const next = LIST_ITEM.exec(lines[i]);
        if (next && /\d/.test(next[2]) === ordered) items.push(next[3]);
        else if (lines[i].trim() && /^\s{2,}/.test(lines[i]) && !FENCE.test(lines[i]))
          items[items.length - 1] += " " + lines[i].trim();
        else {
          i--;
          break;
        }
      }
      blocks.push({ kind: "list", ordered, items });
      continue;
    }
    const quote = QUOTE.exec(line);
    if (quote) {
      flushPara();
      const text = [quote[1]];
      while (i + 1 < lines.length && QUOTE.test(lines[i + 1])) text.push(QUOTE.exec(lines[++i])![1]);
      blocks.push({ kind: "quote", text: text.join(" ") });
      continue;
    }
    if (!line.trim()) {
      flushPara();
      continue;
    }
    para.push(line.trim());
  }
  flushPara();
  return blocks;
}

const INLINE_NO_CODE =
  /\*\*([\s\S]+?)\*\*|__([\s\S]+?)__|\*([^*\s][^*]*?)\*|(?<![\w])_([^_\s][^_]*?)_(?![\w])|\[([^\]]+)\]\((https?:\/\/[^\s)]+)\)/g;

/**
 * Linear-time inline parser: scans backtick code spans directly (preventing
 * regex backtracking on runs of unmatched backticks) and caps nesting depth.
 */
export function parseInline(text: string, depth = 0): Inline[] {
  if (depth >= MAX_INLINE_DEPTH) return text ? [{ kind: "text", text }] : [];
  const out: Inline[] = [];
  let segStart = 0;
  let i = 0;

  const flushPlain = (end: number) => {
    if (end <= segStart) return;
    const chunk = text.slice(segStart, end);
    let last = 0;
    for (const m of chunk.matchAll(INLINE_NO_CODE)) {
      const start = m.index ?? 0;
      if (start > last) out.push({ kind: "text", text: chunk.slice(last, start) });
      if (m[1] ?? m[2]) out.push({ kind: "bold", children: parseInline(m[1] ?? m[2], depth + 1) });
      else if (m[3] ?? m[4]) out.push({ kind: "italic", children: parseInline(m[3] ?? m[4], depth + 1) });
      else if (m[5]) out.push({ kind: "link", text: m[5], href: m[6] });
      last = start + m[0].length;
    }
    if (last < chunk.length) out.push({ kind: "text", text: chunk.slice(last) });
  };

  while (i < text.length) {
    if (text[i] !== "`") {
      i++;
      continue;
    }
    let ticks = 0;
    while (i + ticks < text.length && text[i + ticks] === "`") ticks++;
    // Find matching closing run of exact length `ticks`.
    let j = i + ticks;
    let found = -1;
    while (j < text.length) {
      if (text[j] === "`") {
        let closeTicks = 0;
        while (j + closeTicks < text.length && text[j + closeTicks] === "`") closeTicks++;
        if (closeTicks === ticks) {
          found = j;
          break;
        }
        j += closeTicks;
      } else {
        j++;
      }
    }
    if (found > i + ticks) {
      flushPlain(i);
      const raw = text.slice(i + ticks, found);
      out.push({ kind: "code", text: raw.trim() === "" ? raw : raw.replace(/^ (.*) $/, "$1") });
      i = found + ticks;
      segStart = i;
    } else {
      i += ticks;
    }
  }
  flushPlain(text.length);
  return out;
}

/** Shell-like code block languages, offered for inserting into a terminal. */
export function isShellLang(lang: string): boolean {
  return [
    "",
    "sh",
    "bash",
    "zsh",
    "fish",
    "shell",
    "console",
    "powershell",
    "pwsh",
    "ps1",
    "ps",
    "cmd",
    "bat",
    "batch",
  ].includes(lang);
}
