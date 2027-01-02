/** @type {import("prettier").Config} */
export default {
  printWidth: 100,
  tabWidth: 2,
  useTabs: false,
  singleQuote: false,
  trailingComma: "all",
  semi: true,
  endOfLine: "lf",
  // A document's lines end at the width too: an agent's search leaves out a line of more than
  // 500 bytes, and most of what was decided stood in such lines.
  proseWrap: "always",
  // Keep the author's key quoting. `as-needed` would rewrite every quoted key in the repo.
  quoteProps: "preserve",
};
