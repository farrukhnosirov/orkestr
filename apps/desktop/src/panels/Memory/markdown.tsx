/**
 * Lightweight, safe markdown renderer. Produces React elements only — raw
 * HTML in the source is shown as text, never injected. Supports headings,
 * paragraphs, bullet / ordered lists (loose, nested, numbered from any
 * start), GFM pipe tables, block quotes, fenced code, inline code, bold,
 * italic and http(s) links.
 */
import type { ReactNode } from "react";

export type Block =
  | { type: "heading"; level: number; text: string }
  | { type: "paragraph"; text: string }
  | {
      type: "list";
      ordered: boolean;
      /** Number of the first item (ordered lists). */
      start: number;
      /** Inline text of each item. */
      items: string[];
      /** Nested blocks of each item (sub-lists, code, further paragraphs). */
      children: Block[][];
    }
  | { type: "table"; header: string[]; rows: string[][] }
  | { type: "quote"; text: string }
  | { type: "code"; lang: string; text: string };

const BULLET = /^(\s*)([-*+])\s+(.*)$/;
const ORDERED = /^(\s*)(\d{1,9})[.)]\s+(.*)$/;
const TABLE_SEP = /^\s*\|?\s*:?-{3,}:?\s*(\|\s*:?-{3,}:?\s*)*\|?\s*$/;

function indentOf(line: string): number {
  let n = 0;
  for (const ch of line) {
    if (ch === " ") n += 1;
    else if (ch === "\t") n += 4;
    else break;
  }
  return n;
}

const isBlank = (l: string | undefined) => l === undefined || /^\s*$/.test(l);

/** Cells of a pipe-table row (`| a | b |` → `["a", "b"]`; `\|` stays a literal pipe). */
function tableCells(line: string): string[] {
  const body = line.trim().replace(/^\|/, "").replace(/(?<!\\)\|$/, "");
  return body.split(/(?<!\\)\|/).map((c) => c.trim().replace(/\\\|/g, "|"));
}

function isTableStart(lines: readonly string[], i: number): boolean {
  const l = lines[i] ?? "";
  return l.includes("|") && TABLE_SEP.test(lines[i + 1] ?? "") && (lines[i + 1] ?? "").includes("-");
}

interface ItemMatch {
  indent: number;
  ordered: boolean;
  num: number;
  /** Column where the item's text starts (nested content aligns to it). */
  content: number;
  text: string;
}

function matchItem(line: string): ItemMatch | null {
  const o = ORDERED.exec(line);
  if (o) {
    const indent = indentOf(o[1] ?? "");
    return { indent, ordered: true, num: Number(o[2]), content: indent + (o[2] ?? "").length + 2, text: o[3] ?? "" };
  }
  const b = BULLET.exec(line);
  if (b) {
    const indent = indentOf(b[1] ?? "");
    return { indent, ordered: false, num: 1, content: indent + 2, text: b[3] ?? "" };
  }
  return null;
}

/** Removes up to `n` columns of leading indentation. */
function dedent(line: string, n: number): string {
  let cut = 0;
  let col = 0;
  while (cut < line.length && col < n) {
    const ch = line[cut];
    if (ch === " ") col += 1;
    else if (ch === "\t") col += 4;
    else break;
    cut += 1;
  }
  return line.slice(cut);
}

/**
 * One list starting at `start`: items of the same kind at the same indent,
 * across blank lines (loose list), with deeper-indented lines as the item's
 * nested content. Returns the block and the index after it.
 */
function parseList(lines: readonly string[], start: number, depth: number): [Block, number] {
  const first = matchItem(lines[start] ?? "") as ItemMatch;
  const items: string[] = [];
  const childLines: string[][] = [];
  let i = start;
  while (i < lines.length) {
    const line = lines[i] ?? "";
    const m = matchItem(line);
    if (m && m.indent <= first.indent) {
      if (m.ordered !== first.ordered || m.indent < first.indent) break;
      items.push(m.text);
      childLines.push([]);
      i += 1;
      continue;
    }
    const cur = childLines[childLines.length - 1] as string[];
    if (isBlank(line)) {
      // A blank line continues the list only if more of it follows.
      let j = i + 1;
      while (j < lines.length && isBlank(lines[j])) j += 1;
      const next = lines[j];
      if (next === undefined) break;
      const nm = matchItem(next);
      const continues = (nm && nm.indent === first.indent && nm.ordered === first.ordered) || indentOf(next) > first.indent;
      if (!continues) break;
      cur.push("");
      i += 1;
      continue;
    }
    if (indentOf(line) > first.indent) {
      cur.push(dedent(line, first.content));
      i += 1;
      continue;
    }
    // Lazy continuation of the item's text (no blank line before it).
    if (!isBlank(lines[i - 1]) && cur.length === 0 && !/^\s*(```|~~~|>|#{1,6}\s)/.test(line) && !isTableStart(lines, i)) {
      items[items.length - 1] = `${items[items.length - 1] ?? ""} ${line.trim()}`;
      i += 1;
      continue;
    }
    break;
  }
  const children = childLines.map((cl, k) => {
    // Plain text right under the item (before any blank / nested block) belongs to its text.
    let n = 0;
    while (n < cl.length && !isBlank(cl[n]) && !matchItem(cl[n] ?? "") && !/^\s*(```|~~~|>|#{1,6}\s)/.test(cl[n] ?? "")) n += 1;
    if (n > 0) items[k] = [items[k] ?? "", ...cl.slice(0, n).map((l) => l.trim())].join(" ");
    const rest = cl.slice(n);
    return rest.some((l) => !isBlank(l)) && depth < 8 ? parseBlocksAt(rest, depth + 1) : [];
  });
  return [{ type: "list", ordered: first.ordered, start: first.num, items, children }, i];
}

/** Splits markdown into blocks. */
export function parseBlocks(src: string): Block[] {
  return parseBlocksAt(src.replace(/\r\n?/g, "\n").split("\n"), 0);
}

function parseBlocksAt(lines: readonly string[], depth: number): Block[] {
  const blocks: Block[] = [];
  let i = 0;
  while (i < lines.length) {
    const line = lines[i] ?? "";
    const fence = /^\s*(```|~~~)\s*([\w+-]*)\s*$/.exec(line);
    if (fence) {
      const marker = fence[1] ?? "```";
      const body: string[] = [];
      i += 1;
      while (i < lines.length && !(lines[i] ?? "").trim().startsWith(marker)) {
        body.push(lines[i] ?? "");
        i += 1;
      }
      i += 1; // closing fence (or EOF)
      blocks.push({ type: "code", lang: fence[2] ?? "", text: body.join("\n") });
      continue;
    }
    const heading = /^\s{0,3}(#{1,6})\s+(.*?)\s*#*\s*$/.exec(line);
    if (heading) {
      blocks.push({ type: "heading", level: (heading[1] ?? "#").length, text: heading[2] ?? "" });
      i += 1;
      continue;
    }
    if (/^\s*$/.test(line)) {
      i += 1;
      continue;
    }
    if (matchItem(line)) {
      const [list, next] = parseList(lines, i, depth);
      blocks.push(list);
      i = next;
      continue;
    }
    if (isTableStart(lines, i)) {
      const header = tableCells(line);
      const rows: string[][] = [];
      i += 2;
      while (i < lines.length && !isBlank(lines[i]) && (lines[i] ?? "").includes("|")) {
        const cells = tableCells(lines[i] ?? "");
        rows.push(header.map((_, c) => cells[c] ?? ""));
        i += 1;
      }
      blocks.push({ type: "table", header, rows });
      continue;
    }
    if (/^\s*>/.test(line)) {
      const body: string[] = [];
      while (i < lines.length && /^\s*>/.test(lines[i] ?? "")) {
        body.push((lines[i] ?? "").replace(/^\s*>\s?/, ""));
        i += 1;
      }
      blocks.push({ type: "quote", text: body.join(" ") });
      continue;
    }
    const para: string[] = [];
    while (i < lines.length) {
      const l = lines[i] ?? "";
      if (/^\s*$/.test(l) || /^\s*(```|~~~)/.test(l) || /^\s{0,3}#{1,6}\s/.test(l) || /^\s*([-*+]|\d+[.)])\s/.test(l) || /^\s*>/.test(l) || isTableStart(lines, i)) break;
      para.push(l.trim());
      i += 1;
    }
    blocks.push({ type: "paragraph", text: para.join(" ") });
  }
  return blocks;
}

const INLINE = /(`[^`]+`)|(\*\*[^*]+\*\*)|(\*[^*\s][^*]*\*)|((?<![\p{L}\p{N}_])_[^_\s](?:[^_]*[^_\s])?_(?![\p{L}\p{N}_]))|(\[[^\]]+\]\([^)\s]+\))/gu;

/** True for links that may be rendered as anchors. */
export function isSafeUrl(url: string): boolean {
  return /^https?:\/\/[^\s]+$/i.test(url);
}

/** Renders inline markdown to React nodes. */
export function renderInline(text: string, keyPrefix = "i"): ReactNode[] {
  const out: ReactNode[] = [];
  let last = 0;
  let n = 0;
  for (const m of text.matchAll(INLINE)) {
    const idx = m.index ?? 0;
    if (idx > last) out.push(text.slice(last, idx));
    const tok = m[0];
    const key = `${keyPrefix}-${n++}`;
    if (m[1]) out.push(<code key={key}>{tok.slice(1, -1)}</code>);
    else if (m[2]) out.push(<strong key={key}>{renderInline(tok.slice(2, -2), key)}</strong>);
    else if (m[3] || m[4]) out.push(<em key={key}>{renderInline(tok.slice(1, -1), key)}</em>);
    else {
      const link = /^\[([^\]]+)\]\(([^)\s]+)\)$/.exec(tok);
      const label = link?.[1] ?? tok;
      const url = link?.[2] ?? "";
      out.push(
        isSafeUrl(url) ? (
          <a key={key} href={url} target="_blank" rel="noreferrer noopener">
            {label}
          </a>
        ) : (
          <span key={key} title={url}>
            {label}
          </span>
        ),
      );
    }
    last = idx + tok.length;
  }
  if (last < text.length) out.push(text.slice(last));
  return out;
}

/** Safe markdown view. */
export function Markdown({ source, className }: { source: string; className?: string }) {
  return <div className={className ?? "md"}>{renderBlocks(parseBlocks(source), "b")}</div>;
}

function renderBlocks(blocks: readonly Block[], prefix: string): ReactNode[] {
  return blocks.map((b, i) => {
    const key = `${prefix}${i}`;
    switch (b.type) {
      case "heading": {
        const level = Math.min(6, b.level + 2);
        const Tag = `h${level}` as "h3" | "h4" | "h5" | "h6";
        return <Tag key={key}>{renderInline(b.text, key)}</Tag>;
      }
      case "paragraph":
        return <p key={key}>{renderInline(b.text, key)}</p>;
      case "list": {
        const items = b.items.map((it, j) => (
          <li key={`${key}-${j}`}>
            {renderInline(it, `${key}-${j}`)}
            {renderBlocks(b.children[j] ?? [], `${key}-${j}-`)}
          </li>
        ));
        return b.ordered ? (
          <ol key={key} start={b.start !== 1 ? b.start : undefined}>
            {items}
          </ol>
        ) : (
          <ul key={key}>{items}</ul>
        );
      }
      case "table":
        return (
          <table key={key}>
            <thead>
              <tr>
                {b.header.map((h, c) => (
                  <th key={c}>{renderInline(h, `${key}-h${c}`)}</th>
                ))}
              </tr>
            </thead>
            <tbody>
              {b.rows.map((r, ri) => (
                <tr key={ri}>
                  {r.map((cell, c) => (
                    <td key={c}>{renderInline(cell, `${key}-${ri}-${c}`)}</td>
                  ))}
                </tr>
              ))}
            </tbody>
          </table>
        );
      case "quote":
        return <blockquote key={key}>{renderInline(b.text, key)}</blockquote>;
      case "code":
        return (
          <pre key={key} data-lang={b.lang || undefined}>
            <code>{b.text}</code>
          </pre>
        );
      default:
        return null;
    }
  });
}

/** Renders an FTS snippet whose matches are wrapped in U+0002 … U+0003 as `<mark>`. */
export function Highlighted({ text }: { text: string }) {
  return <>{splitHighlights(text).map((s, i) => (s.mark ? <mark key={i}>{s.text}</mark> : <span key={i}>{s.text}</span>))}</>;
}

/** Splits a snippet into plain / marked segments. */
export function splitHighlights(text: string): { text: string; mark: boolean }[] {
  const out: { text: string; mark: boolean }[] = [];
  let mark = false;
  let buf = "";
  for (const ch of text) {
    if (ch === "\u0002" || ch === "\u0003") {
      if (buf) out.push({ text: buf, mark });
      buf = "";
      mark = ch === "\u0002";
      continue;
    }
    buf += ch;
  }
  if (buf) out.push({ text: buf, mark });
  return out;
}
