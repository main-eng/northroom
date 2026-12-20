import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { test } from "bun:test";
import { FOLDER, written } from "../apps/native/scripts/syntax/grammars";
import { RECORDED, recordedSamples } from "../apps/native/scripts/syntax/record";

// The core colours code itself with shiki's grammars and themes (core/src/highlight.rs), so
// what it reads must be what shiki ships, and its tests' answers what shiki answers.

test("the grammars and themes the core reads are those shiki ships, and no others", async () => {
  const files = await written();
  assert.deepEqual(readdirSync(FOLDER).sort(), [...files.keys()].sort());
  for (const [name, text] of files) {
    assert.equal(readFileSync(join(FOLDER, name), "utf8"), text, name);
  }
});

test("the answers the core's tests compare with are what shiki answers now", () => {
  assert.equal(readFileSync(RECORDED, "utf8"), recordedSamples());
});
