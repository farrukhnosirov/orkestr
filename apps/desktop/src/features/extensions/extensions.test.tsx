import type { ContributionSummary, IconAssociations } from "@orkestr/protocol";
import { render } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { glyphOf, languageOfName, mergeAssociations, resolveIconId } from "./iconTheme";
import { type MdListBlock, parseMarkdown, SafeMarkdown, stripHtml } from "./markdown";
import { isNewerVersion, supportedItems, supportLevel, unsupportedKinds } from "./model";

const assoc = (over: Partial<IconAssociations> = {}): IconAssociations => ({
  file: "file",
  folder: "folder",
  folderExpanded: "folder-open",
  fileExtensions: { ts: "ts", "d.ts": "dts", rs: "rust" },
  fileNames: { "cargo.toml": "cargo" },
  folderNames: { src: "folder-src" },
  folderNamesExpanded: { src: "folder-src-open" },
  languageIds: { markdown: "md" },
  ...over,
});

describe("file icon themes", () => {
  it("follows VS Code precedence", () => {
    const a = assoc();
    expect(resolveIconId(a, "Cargo.toml", "file", false, null)).toBe("cargo");
    expect(resolveIconId(a, "index.d.ts", "file", false, null)).toBe("dts");
    expect(resolveIconId(a, "main.ts", "file", false, null)).toBe("ts");
    expect(resolveIconId(a, "lib.RS", "file", false, null)).toBe("rust");
    expect(resolveIconId(a, "README.md", "file", false, "markdown")).toBe("md");
    expect(resolveIconId(a, "x.unknown", "file", false, null)).toBe("file");
    expect(resolveIconId(a, "src", "dir", false, null)).toBe("folder-src");
    expect(resolveIconId(a, "src", "dir", true, null)).toBe("folder-src-open");
    expect(resolveIconId(a, "other", "dir", true, null)).toBe("folder-open");
    expect(resolveIconId(a, "other", "dir", false, null)).toBe("folder");
  });

  it("merges light overrides", () => {
    const m = mergeAssociations(assoc(), assoc({ file: "file-light", fileExtensions: { ts: "ts-light" }, fileNames: {}, folderNames: {}, folderNamesExpanded: {}, languageIds: {} }));
    expect(m.file).toBe("file-light");
    expect(m.fileExtensions.ts).toBe("ts-light");
    expect(m.fileExtensions.rs).toBe("rust");
  });

  it("decodes glyphs and languages", () => {
    expect(glyphOf("\\E001")).toBe("\uE001");
    expect(glyphOf("A")).toBe("A");
    expect(languageOfName("main.rs")).toBe("rust");
    expect(languageOfName("noext")).toBeNull();
  });
});

describe("safe markdown", () => {
  it("strips html and scripts", () => {
    expect(stripHtml('<p align="center"><img alt="Logo" src="x.png"></p><script>alert(1)</script>Hi &amp; bye')).toBe("LogoHi & bye");
  });

  it("parses blocks", () => {
    const b = parseMarkdown("# Title\n\nSome *text* here\nmore.\n\n- a\n- b\n\n```rust\nfn main() {}\n```\n> quote\n---");
    expect(b.map((x) => x.type)).toEqual(["heading", "paragraph", "list", "code", "quote", "rule"]);
    expect(b[1]).toEqual({ type: "paragraph", text: "Some *text* here more." });
  });

  it("renders no raw html, no images and no navigable links", () => {
    const { container } = render(
      <SafeMarkdown source={'<img src="https://evil/x.png" onerror="alert(1)">\n\n![shot](https://x/y.png) [site](https://example.com) **bold** `code`\n\n<script>alert(1)</script>'} />,
    );
    expect(container.querySelector("img")).toBeNull();
    expect(container.querySelector("script")).toBeNull();
    expect(container.querySelector("a")).toBeNull();
    expect(container.querySelector("strong")?.textContent).toBe("bold");
    expect(container.querySelector("code")?.textContent).toBe("code");
    expect(container.querySelector(".ext-md__link")?.getAttribute("title")).toBe("https://example.com");
    expect(container.textContent).toContain("shot");
  });

  it("README mode keeps code spans intact while stripping tags around them", () => {
    const b = parseMarkdown("Use `Vec<T>` here <b>now</b>");
    expect(b[0]).toEqual({ type: "paragraph", text: "Use `Vec<T>` here now" });
  });

  it("chat mode shows HTML as text and leaves code spans alone", () => {
    const { container } = render(<SafeMarkdown mode="chat" source={"Wrap it in <div> tags; the type is `Option<Vec<u8>>`."} />);
    expect(container.querySelector(".ext-md div")).toBeNull();
    expect(container.textContent).toBe("Wrap it in <div> tags; the type is Option<Vec<u8>>.");
    expect(container.querySelector("code")?.textContent).toBe("Option<Vec<u8>>");
  });

  it("does not italicize underscores inside identifiers", () => {
    const { container } = render(<SafeMarkdown mode="chat" source={"Call snake_case_name and my_var_x, but _this_ is italic and *that* too; 2 * 3 * 4 is math."} />);
    expect([...container.querySelectorAll("em")].map((e) => e.textContent)).toEqual(["this", "that"]);
    expect(container.textContent).toContain("snake_case_name and my_var_x");
    expect(container.textContent).toContain("2 * 3 * 4");
  });

  it("keeps numbering of loose ordered lists and nests indented items", () => {
    const b = parseMarkdown("1. First\n\n2. Second\n   - sub a\n   - sub b\n\n3. Third\n\n```sh\nnpm i\n```\n\n4. Fourth", "chat");
    expect(b.map((x) => x.type)).toEqual(["list", "code", "list"]);
    const first = b[0] as MdListBlock;
    expect(first.items.map((i) => i.text)).toEqual(["First", "Second", "Third"]);
    expect(first.items[1]?.children[0]?.items.map((i) => i.text)).toEqual(["sub a", "sub b"]);
    const { container } = render(<SafeMarkdown mode="chat" source={"1. a\n\n```\nx\n```\n\n2. b"} />);
    expect(container.querySelectorAll("ol")[1]?.getAttribute("start")).toBe("2");
  });

  it("renders simple GFM tables", () => {
    const { container } = render(<SafeMarkdown mode="chat" source={"| Name | Size |\n|:-----|-----:|\n| `a|b` | 1 |\n| c | 2 |\n\nAfter."} />);
    expect([...container.querySelectorAll("th")].map((c) => c.textContent)).toEqual(["Name", "Size"]);
    expect([...container.querySelectorAll("tbody tr")].map((r) => [...r.querySelectorAll("td")].map((c) => c.textContent))).toEqual([
      ["a|b", "1"],
      ["c", "2"],
    ]);
    expect((container.querySelectorAll("td")[1] as HTMLElement).style.textAlign).toBe("right");
    expect(container.querySelector("p")?.textContent).toBe("After.");
  });
});

describe("compatibility summary", () => {
  const empty: ContributionSummary = {
    themes: [],
    iconThemes: [],
    grammars: [],
    languages: [],
    snippets: [],
    languageServers: [],
    unsupported: [],
    hasCode: false,
  };

  it("classifies support", () => {
    const theme = { ...empty, themes: [{ id: "d", label: "Dracula", uiTheme: "vs-dark", path: "t.json" }] };
    expect(supportLevel(theme)).toBe("full");
    expect(supportedItems(theme)).toEqual([{ key: "themes", count: 1, detail: "Dracula" }]);
    const mixed = { ...theme, unsupported: [{ kind: "commands", count: 3 }, { kind: "activation", count: 1 }], hasCode: true };
    expect(supportLevel(mixed)).toBe("partial");
    expect(unsupportedKinds(mixed)).toEqual(["commands"]);
    expect(supportLevel({ ...empty, hasCode: true })).toBe("none");
  });
});

describe("isNewerVersion", () => {
  it("compares numerically, segment by segment", () => {
    expect(isNewerVersion("2.1.294", "2.1.292")).toBe(true);
    expect(isNewerVersion("2.1.10", "2.1.9")).toBe(true);
    expect(isNewerVersion("2.1.292", "2.1.292")).toBe(false);
    expect(isNewerVersion("2.1.290", "2.1.292")).toBe(false);
    expect(isNewerVersion(null, "1.0.0")).toBe(false);
    expect(isNewerVersion("1.0.0", null)).toBe(false);
  });
});
