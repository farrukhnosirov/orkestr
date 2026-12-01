/**
 * A small, safe Markdown renderer for untrusted text: extension READMEs and
 * release notes (`mode="readme"`, the default) and Claude / Codex answers
 * (`mode="chat"`).
 *
 * Output is built from React elements only — no `dangerouslySetInnerHTML`,
 * scripts never run. In README mode raw HTML is shown as plain text with the
 * tags stripped (README layout markup is noise); in chat mode HTML is not a
 * markup at all — it is shown literally, as the model wrote it (`<div>` in an
 * explanation must stay visible). Code spans are never touched in either
 * mode. Images are not loaded (the CSP allows no remote images, and README
 * images are tracking-capable): their alt text is shown instead. Links are
 * not navigable inside Orkestr; their target is shown on hover.
 */
import { memo, type ReactNode, useMemo } from "react";

import "./extensions.css";

export type MdMode = "readme" | "chat";

export interface MdListItem {
  text: string;
  /** Nested (more indented) lists under this item. */
  children: MdListBlock[];
}

export interface MdListBlock {
  type: "list";
  ordered: boolean;
  /** Number of the first item of an ordered list (loose lists split by code keep counting). */
  start?: number;
  items: MdListItem[];
}

export type MdAlign = "left" | "center" | "right" | null;

export type MdBlock =
  | { type: "heading"; level: number; text: string }
  | { type: "paragraph"; text: string }
  | { type: "code"; lang: string; text: string }
  | MdListBlock
  | { type: "table"; head: string[]; align: MdAlign[]; rows: string[][] }
  | { type: "quote"; text: string }
  | { type: "rule" };

/** A code span: a run of backticks, content, the same run (CommonMark). */
const CODE_SPAN = /(`+)(?:[^`]|[^`][\s\S]*?[^`])\1(?!`)/g;

/** Applies `fn` to the text outside code spans; code spans are kept verbatim. */
function mapOutsideCode(s: string, fn: (part: string) => string): string {
  let out = "";
  let last = 0;
  for (const m of s.matchAll(CODE_SPAN)) {
    out += fn(s.slice(last, m.index)) + m[0];
    last = m.index + m[0].length;
  }
  return out + fn(s.slice(last));
}

function decodeEntities(s: string): string {
  return s
    .replace(/&nbsp;/g, " ")
    .replace(/&lt;/g, "<")
    .replace(/&gt;/g, ">")
    .replace(/&quot;/g, '"')
    .replace(/&#39;/g, "'")
    .replace(/&amp;/g, "&");
}

/** Strips HTML tags (keeps their text) and decodes a few entities. */
export function stripHtml(s: string): string {
  return decodeEntities(
    s
      .replace(/<!--[\s\S]*?-->/g, "")
      .replace(/<(script|style)\b[\s\S]*?<\/\1\s*>/gi, "")
      .replace(/<img\b[^>]*\balt\s*=\s*["']([^"']*)["'][^>]*>/gi, "$1")
      .replace(/<[^>]+>/g, ""),
  );
}

/** Inline text cleanup per mode; code spans are left as they are. */
function cleaner(mode: MdMode): (s: string) => string {
  return mode === "readme" ? (s) => mapOutsideCode(s, stripHtml) : (s) => mapOutsideCode(s, decodeEntities);
}

const FENCE = /^\s*(```|~~~)\s*([\w+-]*)/;
const ITEM = /^(\s*)([-*+]|\d+[.)])\s+(.*)$/;
const TABLE_DELIM = /^\s*\|?\s*:?-+:?\s*(\|\s*:?-+:?\s*)*\|?\s*$/;

function indentOf(s: string): number {
  return (/^[ \t]*/.exec(s)?.[0] ?? "").replace(/\t/g, "    ").length;
}

const isOrdered = (marker: string) => /\d/.test(marker);

/** Parses a (possibly loose, possibly nested) list starting at `start`. */
function parseList(lines: string[], start: number, clean: (s: string) => string): { block: MdListBlock; next: number } {
  const first = ITEM.exec(lines[start] ?? "");
  const base = indentOf(first?.[1] ?? "");
  const ordered = isOrdered(first?.[2] ?? "");
  const block: MdListBlock = { type: "list", ordered, items: [] };
  if (ordered) block.start = Number.parseInt(first?.[2] ?? "1", 10);
  let j = start;
  while (j < lines.length) {
    const line = lines[j] ?? "";
    const last = block.items[block.items.length - 1];
    const m = ITEM.exec(line);
    if (m) {
      const ind = indentOf(m[1] ?? "");
      if (ind < base) break;
      if (ind > base && last) {
        const sub = parseList(lines, j, clean);
        last.children.push(sub.block);
        j = sub.next;
        continue;
      }
      if (isOrdered(m[2] ?? "") !== ordered) break;
      block.items.push({ text: clean(m[3] ?? ""), children: [] });
      j++;
      continue;
    }
    if (line.trim() === "") {
      // A loose list: blank lines between items keep the list (and its numbering).
      let k = j + 1;
      while (k < lines.length && (lines[k] ?? "").trim() === "") k++;
      const n = ITEM.exec(lines[k] ?? "");
      const ind = n ? indentOf(n[1] ?? "") : -1;
      if (n && (ind > base || (ind === base && isOrdered(n[2] ?? "") === ordered))) {
        j = k;
        continue;
      }
      break;
    }
    // An indented continuation line of the last item.
    if (last && indentOf(line) > base && !FENCE.test(line)) {
      last.text = `${last.text} ${clean(line.trim())}`.trim();
      j++;
      continue;
    }
    break;
  }
  return { block, next: j };
}

/** Splits a table row into cells (pipes inside code spans and `\|` are kept). */
function splitRow(line: string): string[] {
  let s = line.trim();
  if (s.startsWith("|")) s = s.slice(1);
  if (s.endsWith("|") && !s.endsWith("\\|")) s = s.slice(0, -1);
  const cells: string[] = [];
  let cur = "";
  let tick = 0;
  for (let i = 0; i < s.length; i++) {
    const c = s[i] ?? "";
    if (c === "`") {
      let run = 0;
      while (s[i + run] === "`") run++;
      tick = tick === 0 ? run : tick === run ? 0 : tick;
      cur += s.slice(i, i + run);
      i += run - 1;
    } else if (c === "\\" && s[i + 1] === "|") {
      cur += "|";
      i++;
    } else if (c === "|" && tick === 0) {
      cells.push(cur.trim());
      cur = "";
    } else cur += c;
  }
  cells.push(cur.trim());
  return cells;
}

function alignOf(cell: string): MdAlign {
  const l = cell.startsWith(":");
  const r = cell.endsWith(":");
  return l && r ? "center" : r ? "right" : l ? "left" : null;
}

/** Parses Markdown into blocks (CommonMark subset plus GFM tables). */
export function parseMarkdown(src: string, mode: MdMode = "readme"): MdBlock[] {
  const clean = cleaner(mode);
  const lines = src.replace(/\r\n?/g, "\n").split("\n");
  const out: MdBlock[] = [];
  let para: string[] = [];
  const flush = () => {
    const text = clean(para.join(" ")).trim();
    if (text) out.push({ type: "paragraph", text });
    para = [];
  };
  for (let i = 0; i < lines.length; i++) {
    const line = lines[i] ?? "";
    const fence = FENCE.exec(line);
    if (fence) {
      flush();
      const close = fence[1] ?? "```";
      const body: string[] = [];
      i++;
      while (i < lines.length && !(lines[i] ?? "").trim().startsWith(close)) body.push(lines[i++] ?? "");
      out.push({ type: "code", lang: fence[2] ?? "", text: body.join("\n") });
      continue;
    }
    const heading = /^(#{1,6})\s+(.*?)\s*#*\s*$/.exec(line);
    if (heading) {
      flush();
      const text = clean(heading[2] ?? "").trim();
      if (text) out.push({ type: "heading", level: (heading[1] ?? "#").length, text });
      continue;
    }
    if (/^\s*([-*_])(\s*\1){2,}\s*$/.test(line)) {
      flush();
      out.push({ type: "rule" });
      continue;
    }
    if (ITEM.test(line)) {
      flush();
      const { block, next } = parseList(lines, i, clean);
      out.push(block);
      i = next - 1;
      continue;
    }
    const delim = lines[i + 1] ?? "";
    if (line.includes("|") && TABLE_DELIM.test(delim) && (delim.includes("|") || line.trim().startsWith("|"))) {
      const head = splitRow(line);
      const align = splitRow(delim).map(alignOf);
      if (align.length === head.length) {
        flush();
        const rows: string[][] = [];
        i += 2;
        while (i < lines.length && (lines[i] ?? "").trim() !== "" && (lines[i] ?? "").includes("|")) {
          const cells = splitRow(lines[i] ?? "").slice(0, head.length);
          while (cells.length < head.length) cells.push("");
          rows.push(cells.map(clean));
          i++;
        }
        i--;
        out.push({ type: "table", head: head.map(clean), align, rows });
        continue;
      }
    }
    const quote = /^\s*>\s?(.*)$/.exec(line);
    if (quote) {
      flush();
      out.push({ type: "quote", text: clean(quote[1] ?? "") });
      continue;
    }
    if (line.trim() === "") {
      flush();
      continue;
    }
    para.push(line.trim());
  }
  flush();
  return out;
}

/**
 * Inline syntax. Emphasis needs non-space inside the delimiters, and `_` /
 * `__` count only at word boundaries — `snake_case_name` stays as written.
 */
const INLINE = new RegExp(
  [
    /(`+)([^`]|[^`][\s\S]*?[^`])\1(?!`)/.source, // 1, 2: code span
    /!\[([^\]]*)\]\([^)]*\)/.source, // 3: image
    /\[([^\]]+)\]\(([^)\s]+)[^)]*\)/.source, // 4, 5: link
    /\*\*(?!\s)([^*]+?)(?<!\s)\*\*/.source, // 6: bold
    /(?<![\p{L}\p{N}_])__(?!\s)([^_]+?)(?<!\s)__(?![\p{L}\p{N}_])/u.source, // 7: bold
    /\*(?!\s)([^*]+?)(?<!\s)\*/.source, // 8: italic
    /(?<![\p{L}\p{N}_])_(?!\s)([^_]+?)(?<!\s)_(?![\p{L}\p{N}_])/u.source, // 9: italic
  ]
    .map((s) => `(?:${s})`)
    .join("|"),
  "gu",
);

/** Inline Markdown → React nodes (code, bold, italic, links as text, images as alt text). */
export function renderInline(text: string, keyPrefix = "i"): ReactNode[] {
  const out: ReactNode[] = [];
  let last = 0;
  let n = 0;
  for (const m of text.matchAll(INLINE)) {
    if (m.index > last) out.push(text.slice(last, m.index));
    const key = `${keyPrefix}${n++}`;
    if (m[1] !== undefined) {
      const body = m[2] ?? "";
      const code = body.length > 2 && body.startsWith(" ") && body.endsWith(" ") && body.trim() ? body.slice(1, -1) : body;
      out.push(<code key={key}>{code}</code>);
    } else if (m[0].startsWith("![")) {
      if (m[3]) out.push(<span key={key} className="ext-md__img">{m[3]}</span>);
    } else if (m[4] !== undefined) out.push(<span key={key} className="ext-md__link" title={m[5]}>{m[4]}</span>);
    else if ((m[6] ?? m[7]) !== undefined) out.push(<strong key={key}>{m[6] ?? m[7]}</strong>);
    else if ((m[8] ?? m[9]) !== undefined) out.push(<em key={key}>{m[8] ?? m[9]}</em>);
    last = m.index + m[0].length;
  }
  if (last < text.length) out.push(text.slice(last));
  return out;
}

function ListView({ block, k }: { block: MdListBlock; k: string }) {
  const items = block.items.map((it, j) => (
    <li key={`${k}-${j}`}>
      {renderInline(it.text, `${k}-${j}`)}
      {it.children.map((c, ci) => (
        <ListView key={`${k}-${j}-${ci}`} block={c} k={`${k}-${j}-${ci}`} />
      ))}
    </li>
  ));
  return block.ordered ? (
    <ol start={block.start !== undefined && block.start !== 1 ? block.start : undefined}>{items}</ol>
  ) : (
    <ul>{items}</ul>
  );
}

/** Renders untrusted Markdown safely (memoized: a chat re-renders unchanged answers often). */
export const SafeMarkdown = memo(function SafeMarkdown({ source, maxBlocks = 400, mode = "readme" }: { source: string; maxBlocks?: number; mode?: MdMode }) {
  const blocks = useMemo(() => parseMarkdown(source, mode).slice(0, maxBlocks), [source, mode, maxBlocks]);
  return (
    <div className="ext-md">
      {blocks.map((b, i) => {
        const k = `b${i}`;
        switch (b.type) {
          case "heading": {
            const level = Math.min(6, b.level + 1);
            const Tag = `h${level}` as "h2";
            return <Tag key={k}>{renderInline(b.text, k)}</Tag>;
          }
          case "paragraph":
            return <p key={k}>{renderInline(b.text, k)}</p>;
          case "code":
            return (
              <pre key={k}>
                <code>{b.text}</code>
              </pre>
            );
          case "list":
            return <ListView key={k} block={b} k={k} />;
          case "table":
            return (
              <div key={k} className="ext-md__table">
                <table>
                  <thead>
                    <tr>
                      {b.head.map((h, j) => (
                        <th key={j} style={b.align[j] ? { textAlign: b.align[j] ?? undefined } : undefined}>
                          {renderInline(h, `${k}-h${j}`)}
                        </th>
                      ))}
                    </tr>
                  </thead>
                  <tbody>
                    {b.rows.map((row, r) => (
                      <tr key={r}>
                        {row.map((c, j) => (
                          <td key={j} style={b.align[j] ? { textAlign: b.align[j] ?? undefined } : undefined}>
                            {renderInline(c, `${k}-${r}-${j}`)}
                          </td>
                        ))}
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            );
          case "quote":
            return <blockquote key={k}>{renderInline(b.text, k)}</blockquote>;
          case "rule":
            return <hr key={k} />;
        }
      })}
    </div>
  );
});
