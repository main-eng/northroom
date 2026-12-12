import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "bun:test";

const scripts = join(import.meta.dir, "../apps/native/scripts");

test("the startup check leaves an existing folder intact", () => {
  const folder = mkdtempSync(join(tmpdir(), "northroom start "));
  try {
    const file = join(folder, "keep");
    writeFileSync(file, "earlier run");
    const result = spawnSync("sh", [join(scripts, "starts-check.sh"), "/bin/false", folder], {
      env: { ...process.env, NR_START_SECONDS: "0" },
    });
    assert.equal(result.status, 1);
    assert.equal(readFileSync(file, "utf8"), "earlier run");
  } finally {
    rmSync(folder, { recursive: true, force: true });
  }
});

test("a symlink to the filesystem root is outside the scratch area", () => {
  const folder = mkdtempSync(join(tmpdir(), "northroom scratch "));
  try {
    const check = (path: string) => spawnSync("sh", [join(scripts, "scratch-path.sh"), path]);
    assert.equal(check(folder).status, 0);
    const link = join(folder, "outside");
    symlinkSync("/", link, "dir");
    assert.equal(check(link).status, 2);
  } finally {
    rmSync(folder, { recursive: true, force: true });
  }
});
