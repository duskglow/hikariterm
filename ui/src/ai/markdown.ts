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
const HEADING = /^ {0,3}(#{1,6})\s+(.*?)\s*#*\s*$/;
const LIST_ITEM = /^(\s*)([-*+]|\d{1,3}[.)])\s+(.*)$/;
const QUOTE = /^ {0,3}>\s?(.*)$/;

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
        const close = lines[i].trim();
        if (close.startsWith(marker[0].repeat(marker.length)) && /^[`~]+$/.test(close)) {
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
      blocks.push({ kind: "heading", level: heading[1].length, text: heading[2] });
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

const INLINE =
  /(`+)([\s\S]*?[^`])\1(?!`)|\*\*([\s\S]+?)\*\*|__([\s\S]+?)__|\*([^*\s][^*]*?)\*|(?<![\w])_([^_\s][^_]*?)_(?![\w])|\[([^\]]+)\]\((https?:\/\/[^\s)]+)\)/g;

export function parseInline(text: string): Inline[] {
  const out: Inline[] = [];
  let last = 0;
  for (const m of text.matchAll(INLINE)) {
    const start = m.index ?? 0;
    if (start > last) out.push({ kind: "text", text: text.slice(last, start) });
    if (m[1]) out.push({ kind: "code", text: m[2].trim() === "" ? m[2] : m[2].replace(/^ (.*) $/, "$1") });
    else if (m[3] ?? m[4]) out.push({ kind: "bold", children: parseInline(m[3] ?? m[4]) });
    else if (m[5] ?? m[6]) out.push({ kind: "italic", children: parseInline(m[5] ?? m[6]) });
    else if (m[7]) out.push({ kind: "link", text: m[7], href: m[8] });
    last = start + m[0].length;
  }
  if (last < text.length) out.push({ kind: "text", text: text.slice(last) });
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
