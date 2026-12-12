import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "bun:test";
import {
  deckFile,
  workbookFile,
  zipFile,
  type Deck,
} from "../apps/native/scripts/sample-files/office";

function checkParts(bytes: Buffer, check: (read: (name: string) => string) => void) {
  const folder = mkdtempSync(join(tmpdir(), "northroom samples "));
  try {
    const path = join(folder, "sample.zip");
    writeFileSync(path, bytes);
    execFileSync("unzip", ["-tq", path]);
    check((name) => execFileSync("unzip", ["-p", path, name], { encoding: "utf8" }));
  } finally {
    rmSync(folder, { recursive: true, force: true });
  }
}

test("sample workbooks preserve sheet order, prices and special characters", () => {
  const sheets = ["Tea & coffee", "Orders"].map((name) => ({
    name,
    columnWidths: [12, 10],
    header: ["Item", "Price"],
    rows: [["<large>", { dollars: 4.5 }]],
  }));
  const file = workbookFile(sheets);
  assert.deepEqual(file, workbookFile(sheets));
  checkParts(file, (read) => {
    const workbook = read("xl/workbook.xml");
    assert.match(workbook, /Tea &amp; coffee/);
    assert.match(workbook, /Orders" sheetId="2" r:id="rId2"/);
    assert.match(
      read("xl/_rels/workbook.xml.rels"),
      /Id="rId2"[^>]*Target="worksheets\/sheet2.xml"/,
    );
    const sheet = read("xl/worksheets/sheet2.xml");
    assert.match(sheet, /&lt;large&gt;/);
    assert.match(sheet, /<c r="B2" s="2"><v>4\.5<\/v>/);
  });
});

test("sample decks link the master, slide layout, text and picture", () => {
  const box = { xPt: 1, yPt: 2, widthPt: 120, heightPt: 90 };
  const deck: Deck = {
    widthPt: 720,
    heightPt: 480,
    typeface: "A & B",
    accent: "#abcdef",
    ground: "#ffffff",
    pictures: [{ format: "png", bytes: Buffer.from("image") }],
    slides: [
      {
        shapes: [
          {
            ...box,
            kind: "words",
            text: "A < B",
            colour: "#000000",
            bold: true,
            sizePt: 12,
            typeface: "A & B",
            align: "center",
          },
          { ...box, kind: "picture", picture: 0 },
        ],
      },
    ],
  };
  const file = deckFile(deck);
  assert.deepEqual(file, deckFile(deck));
  checkParts(file, (read) => {
    assert.match(read("ppt/presentation.xml"), /<p:sldId id="256" r:id="rId3"/);
    assert.match(
      read("ppt/_rels/presentation.xml.rels"),
      /Id="rId3"[^>]*Target="slides\/slide1.xml"/,
    );
    const slide = read("ppt/slides/slide1.xml");
    assert.match(slide, /A &lt; B/);
    assert.match(slide, /r:embed="rId2"/);
    const links = read("ppt/slides/_rels/slide1.xml.rels");
    assert.match(links, /slideLayouts\/slideLayout1.xml/);
    assert.match(links, /Id="rId2"[^>]*Target="..\/media\/image1.png"/);
    assert.equal(read("ppt/media/image1.png"), "image");
    assert.match(read("ppt/theme/theme1.xml"), /A &amp; B/);
    assert.doesNotMatch(read("ppt/slideMasters/slideMaster1.xml"), /\{ground\}/);
  });
  assert.throws(() => deckFile({ ...deck, pictures: [] }), /Missing deck image/);
});

test("sample archives reject paths outside the staging directory", () => {
  assert.throws(() => zipFile([["../outside", "invalid"]]), /Invalid archive path/);
});
