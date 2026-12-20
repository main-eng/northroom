// Records shiki's colours for samples of every language in both looks, for the core's tests
// (core/src/highlight/recorded.json, read by `highlight::tests`): the core colours each sample
// itself and must answer what shiki answers here, in JavaScriptCore, token for token. Rerun after
// shiki or a sample changes: `bun apps/native/scripts/syntax/record.ts`.
//
// With file paths after `--files`, it records those files instead, to the path after `--out`,
// for a wider comparison run by hand (`NR_HIGHLIGHT_RECORDED=<out> cargo test --release --lib
// highlight::tests::recorded_files -- --ignored`).
import { createHighlighterCore } from "shiki/core";
import { createOnigurumaEngine } from "shiki/engine/oniguruma";
import { readFileSync, writeFileSync } from "node:fs";
import { extname, join } from "node:path";
import { LANGUAGES, THEMES } from "./grammars";

/** Where the samples' answers go. */
export const RECORDED = join(import.meta.dir, "../../core/src/highlight/recorded.json");

/** A sample of each language, each written to reach the parts of its grammar that are hard to
 * get right: embedded languages, rules that last while a line matches, ends that refer back to
 * their begin, and captures tokenized again. */
const SAMPLES: Record<string, string> = {
  markdown: [
    "# Title with `code`",
    "",
    'Some *em* and **strong** and a [link](https://example.com "t").',
    "",
    "> A quote that",
    "> goes on, with `code` in it.",
    "",
    "- one",
    "  - two with **bold**",
    "1. first",
    "",
    "```ts",
    "const x: number = 1; // note",
    "```",
    "",
    "```rust",
    'fn main() { println!("hi"); }',
    "```",
    "",
    "~~~python",
    'def f(): return f"{1}"',
    "~~~",
    "",
    "```html",
    '<div class="a"><script>let a = 1;</script></div>',
    "```",
    "",
    "| a | b |",
    "|---|---|",
    "| 1 | 2 |",
    "",
    "    indented code",
    "<details><summary>Hi</summary></details>",
  ].join("\n"),
  html: [
    "<!doctype html>",
    '<html lang="en">',
    "<head>",
    "  <style>body { color: #fff; } .a > b { margin: 0 }</style>",
    '  <script type="module">',
    "    import x from './x.js';",
    "    const s = `a ${x} b`;",
    "  </script>",
    "</head>",
    "<!-- a comment -->",
    "<body onload=\"go()\"><p data-x='1'>Hi &amp; bye</p></body>",
    "</html>",
  ].join("\n"),
  bash: [
    "#!/usr/bin/env bash",
    "set -euo pipefail",
    'name="${1:-world}"',
    "cat <<EOF",
    "Hello $name",
    "EOF",
    "cat <<-'END'",
    "\tliteral $x",
    "\tEND",
    'for f in *.txt; do echo "$(basename "$f")"; done',
    'case "$1" in',
    "  a|b) echo one ;;",
    "esac",
    "[[ -n $x && $y -gt 2 ]] && echo ok # trailing",
  ].join("\n"),
  python: [
    "import asyncio",
    "from typing import Optional",
    "",
    "@dataclass(frozen=True)",
    "class Shot:",
    '    """A shot.',
    '    Over lines."""',
    "    name: Optional[str] = None",
    "",
    "    async def go(self, n: int = 2) -> str:",
    '        x = f"{self.name!r:>10} and {n + 1}"',
    "        y = r'\\d+' b'bytes' 0x1F 1_000.5e3",
    "        return x if n else lambda a: a ** 2",
  ].join("\n"),
  typescript: [
    "// A module",
    "/** Docs with @param x the thing */",
    "export interface Shot<T extends object = {}> { readonly name?: string; at: T[] }",
    "export enum Kind { A = 1, B }",
    "@decorate()",
    "class A<T> implements B { private x = /ab+c/gi; constructor(public y: number) { super(); } }",
    "const s = `a ${`b ${c}`} d`;",
    "type U = keyof typeof x | Array<Record<string, () => void>>;",
    "async function* gen(): AsyncGenerator<number> { yield await 1n; }",
    "/* over",
    "   lines */ let z = a?.b ?? c!;",
  ].join("\n"),
  tsx: [
    "export const App = ({ name }: { name: string }) => (",
    '  <div className="a" onClick={() => go<number>(1)}>',
    "    {name && <b>{`hi ${name}`}</b>}",
    "    <Comp.Sub {...props} />",
    "  </div>",
    ");",
  ].join("\n"),
  jsx: [
    "import React from 'react';",
    "export default function App() {",
    "  return <ul>{items.map((i) => <li key={i}>{i}</li>)}</ul>;",
    "}",
  ].join("\n"),
  javascript: [
    "'use strict';",
    'const { a, ...rest } = require("x");',
    "export class B extends C { #p = 1; static get q() { return this.#p; } }",
    "label: for (let i = 0; i < 10; i++) { if (i % 2) continue label; }",
    "const re = /[/\\]]+/u, n = 0b1010, t = `x${y}`;",
  ].join("\n"),
  rust: [
    "#![allow(dead_code)]",
    "use std::{fmt, io::Write};",
    "/// Docs",
    "#[derive(Debug, Clone)]",
    "pub struct Shot<'a, T: fmt::Debug + 'a> { name: &'a str, at: Vec<T> }",
    "impl<'a, T: fmt::Debug> Shot<'a, T> {",
    "    pub const MAX: usize = 1_000;",
    "    fn go(&mut self) -> Result<(), Box<dyn std::error::Error>> {",
    '        let raw = r#"a "quoted" b"#;',
    "        let c = |x: u8| x as u32 + b'a' as u32;",
    '        println!("{raw} {}", c(1)); // done',
    "        Ok(())",
    "    }",
    "}",
    "macro_rules! m { ($x:expr) => { $x * 2 }; }",
  ].join("\n"),
  go: [
    "package main",
    "",
    "import (",
    '\t"fmt"',
    ")",
    "",
    "type Shot struct {",
    '\tName string `json:"name"`',
    "}",
    "",
    "func (s *Shot) Go(ch chan<- int) error {",
    "\tgo func() { ch <- 1 }()",
    '\tfmt.Printf("%s %d\\n", s.Name, 0x1f)',
    "\treturn nil",
    "}",
  ].join("\n"),
  yaml: [
    "# config",
    "name: &anchor film",
    "items:",
    "  - one",
    "  - two: 2",
    "    three: [a, \"b\", 'c']",
    "text: |",
    "  over",
    "  lines",
    "ref: *anchor",
    "on: true",
    "---",
    "x: 1.5e3 # n",
  ].join("\n"),
  sql: [
    "-- shots",
    "CREATE TABLE shots (id INTEGER PRIMARY KEY, name TEXT NOT NULL);",
    "SELECT s.id, count(*) AS n FROM shots s",
    "  LEFT JOIN takes t ON t.shot = s.id",
    "WHERE s.name LIKE 'a%' AND s.id > 10 /* note */",
    "GROUP BY s.id ORDER BY n DESC;",
  ].join("\n"),
  css: [
    '@import url("x.css");',
    ":root { --accent: #0af; }",
    "@media (max-width: 600px) and (prefers-color-scheme: dark) {",
    '  .a > b::before, #id:hover { content: "\\201C"; color: var(--accent); }',
    "}",
    "a[href^='http'] { transition: color .2s ease-in-out !important; }",
    "/* done */",
  ].join("\n"),
  json: [
    "{",
    '  "name": "Northroom",',
    '  "n": [1, -2.5e3, true, null],',
    '  "nested": { "esc": "a\\"b\\u00e9" }',
    "}",
  ].join("\n"),
};

/** What each file's extension names, for `--files`. */
const BY_EXTENSION: Record<string, string> = {
  ".md": "markdown",
  ".html": "html",
  ".sh": "bash",
  ".py": "python",
  ".ts": "typescript",
  ".tsx": "tsx",
  ".jsx": "jsx",
  ".js": "javascript",
  ".mjs": "javascript",
  ".rs": "rust",
  ".go": "go",
  ".yml": "yaml",
  ".yaml": "yaml",
  ".sql": "sql",
  ".css": "css",
  ".json": "json",
};

// Copies: shiki adds its own rule to the front of a theme's rules as it reads it, which would
// change the theme `grammars.ts` writes from the same module.
const highlighter = await createHighlighterCore({
  themes: await Promise.all(
    THEMES.map(async (name) => structuredClone((await import(`shiki/themes/${name}.mjs`)).default)),
  ),
  langs: await Promise.all(
    LANGUAGES.map(async (name) => (await import(`shiki/langs/${name}.mjs`)).default),
  ),
  engine: createOnigurumaEngine(import("shiki/wasm")),
});

/** shiki's answer for `code`, as the app's tests read it. */
function answer(code: string, language: string, theme: string): string {
  const result = highlighter.codeToTokens(code, { lang: language, theme });
  return JSON.stringify({
    fg: result.fg,
    lines: result.tokens.map((line) =>
      line.map((token) => [token.content, token.color ?? "", token.fontStyle ?? 0]),
    ),
  });
}

const looks: [string, string][] = [
  ["dark", "github-dark-default"],
  ["light", "github-light-default"],
];

/** The samples' answers, as the core's tests read them. */
export function recordedSamples(): string {
  const recorded = Object.entries(SAMPLES).flatMap(([language, code]) =>
    looks.map(([look, theme]) => ({ language, look, code, answer: answer(code, language, theme) })),
  );
  return `${JSON.stringify(recorded, null, 2)}\n`;
}

if (import.meta.main) {
  const args = Bun.argv.slice(2);
  const files = args.includes("--files") ? args.slice(args.indexOf("--files") + 1) : [];
  if (files.length > 0) {
    const out = args[args.indexOf("--out") + 1];
    const recorded = files.flatMap((path) => {
      const language = BY_EXTENSION[extname(path)];
      const code = readFileSync(path, "utf8");
      if (!language || code.length > 100_000) return [];
      return looks.map(([look, theme]) => ({
        path,
        language,
        look,
        code,
        answer: answer(code, language, theme),
      }));
    });
    writeFileSync(out, JSON.stringify(recorded));
    console.log(`${out}: ${recorded.length} answers`);
  } else {
    writeFileSync(RECORDED, recordedSamples());
    console.log(`${RECORDED}: written`);
  }
}
