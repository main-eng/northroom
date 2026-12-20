// Writes the grammars and themes the core's highlighter reads (`core/src/highlight.rs`) into
// core/assets/generated/syntax: each grammar and theme exactly as shiki 4 ships it, one JSON
// file each. The core runs them itself (`highlight::tokenize`, a port of vscode-textmate), so
// what this writes is data only. Rerun after shiki changes: `bun run syntax`. Run
// `bun install` at the repository's root first; nothing is downloaded.
//
// The grammars and themes are acknowledged in tools/acknowledgements/src/shipped.rs (`WORKS`),
// with their licenses in core/assets/licenses/syntax: a grammar this starts to write goes there
// too.
import { mkdirSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";

/** The languages a file or a code block may name (`highlight::LANGUAGES`), by shiki's names. */
export const LANGUAGES = [
  "javascript",
  "typescript",
  "json",
  "bash",
  "css",
  "html",
  "python",
  "rust",
  "go",
  "yaml",
  "markdown",
  "sql",
  "tsx",
  "jsx",
];

/** The themes: GitHub's, dark and light, as GitHub pairs them. */
export const THEMES = ["github-dark-default", "github-light-default"];

/** Where the files go. */
export const FOLDER = join(import.meta.dir, "../../core/assets/generated/syntax");

type Grammar = { name: string; scopeName: string };

/** Each file's name and text: every grammar the languages bring (an HTML page brings
 * JavaScript and CSS), once, by shiki's name for it, and each theme. */
export async function written(): Promise<Map<string, string>> {
  const files = new Map<string, string>();
  for (const language of LANGUAGES) {
    const grammars: Grammar[] = (await import(`shiki/langs/${language}.mjs`)).default;
    for (const grammar of grammars) {
      files.set(`${grammar.name}.json`, `${JSON.stringify(grammar)}\n`);
    }
  }
  for (const theme of THEMES) {
    const read = (await import(`shiki/themes/${theme}.mjs`)).default;
    files.set(`${theme}.json`, `${JSON.stringify(read)}\n`);
  }
  return files;
}

if (import.meta.main) {
  const files = await written();
  mkdirSync(FOLDER, { recursive: true });
  for (const old of readdirSync(FOLDER)) {
    rmSync(join(FOLDER, old));
  }
  for (const [name, text] of files) {
    writeFileSync(join(FOLDER, name), text);
  }
  console.log(`${FOLDER}: ${files.size} files`);
}
