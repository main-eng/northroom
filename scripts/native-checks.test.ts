import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import {
  copyFileSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  symlinkSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { delimiter, dirname, join } from "node:path";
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

// A Mac builds the engine with its own Metal, and no SDK.
test.skipIf(process.platform === "darwin")("an SDK emptied of its files is fetched again", () => {
  const folder = mkdtempSync(join(tmpdir(), "northroom engine "));
  try {
    const name = "with-speech-engine.sh";
    const version = /^version=(.+)$/m.exec(readFileSync(join(scripts, name), "utf8"))?.[1];
    assert.ok(version);
    const compiler = join(
      folder,
      "target/vulkan-sdk",
      version,
      process.platform === "win32" ? "Bin/glslc.exe" : "bin/glslc",
    );
    for (const made of [join(folder, "scripts"), join(folder, "bin"), dirname(compiler)]) {
      mkdirSync(made, { recursive: true });
    }
    copyFileSync(join(scripts, name), join(folder, "scripts", name));
    // Stands in for the download, which it notes and refuses.
    const asked = join(folder, "asked");
    writeFileSync(join(folder, "bin/curl"), '#!/bin/sh\n: >"$ASKED"\nexit 1\n', { mode: 0o755 });
    const env = { ...process.env, ASKED: asked, VULKAN_SDK: "" };
    const key = Object.keys(env).find((key) => key.toUpperCase() === "PATH") ?? "PATH";
    Object.assign(env, { [key]: join(folder, "bin") + delimiter + process.env[key] });
    const run = () => spawnSync("sh", [join(folder, "scripts", name), "true"], { env });

    assert.notEqual(run().status, 0);
    assert.ok(existsSync(asked), "the folders alone are no SDK");
    rmSync(asked);
    writeFileSync(compiler, "");
    run();
    assert.ok(!existsSync(asked), "one that is there is used");
  } finally {
    rmSync(folder, { recursive: true, force: true });
  }
});
