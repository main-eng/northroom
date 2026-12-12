// Office parts for the Harbor Coffee samples. The static styles, master, blank
// layout and theme in office/ come from the original Northroom sample files.
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { STORY_DATE } from "./story";
import { pinZipDates, run } from "./tools";

type Part = [string, string | Buffer];

export function zipFile(parts: Part[]): Buffer {
  const work = mkdtempSync(join(tmpdir(), "nr-zip-"));
  try {
    for (const [name, bytes] of parts) {
      if (!name || name.startsWith("-") || name.startsWith("/") || name.split("/").includes(".."))
        throw new Error(`Invalid archive path ${name}`);
      const file = join(work, name);
      mkdirSync(dirname(file), { recursive: true });
      writeFileSync(file, bytes);
    }
    const names = parts.map(([name]) => name);
    return pinZipDates(run("zip", ["-X", "-q", "-", ...names], { cwd: work }), STORY_DATE);
  } finally {
    rmSync(work, { recursive: true, force: true });
  }
}

const template = (file: string) => readFileSync(join(import.meta.dir, "office", file), "utf8");
const escape = (s: string) => Bun.escapeHTML(s);
const schema = "http://schemas.openxmlformats.org";
const rel = `${schema}/officeDocument/2006/relationships`;
const sheetNS = `${schema}/spreadsheetml/2006/main`;

function relationships(links: [string, string][]): string {
  const tags = links.map(
    ([kind, path], i) =>
      `<Relationship Id="rId${i + 1}" Type="${rel}/${kind}" Target="${escape(path)}"/>`,
  );
  return `<Relationships xmlns="${schema}/package/2006/relationships">${tags.join("")}</Relationships>`;
}

function office(main: string, parts: Part[], types: [string, string][]): Buffer {
  const tags = types.map(
    ([file, kind]) =>
      `<Override PartName="/${file}" ContentType="application/vnd.openxmlformats-officedocument.${kind}+xml"/>`,
  );
  const manifest = `<Types xmlns="${schema}/package/2006/content-types">
    <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
    <Default Extension="xml" ContentType="application/xml"/>
    <Default Extension="jpeg" ContentType="image/jpeg"/>
    <Default Extension="png" ContentType="image/png"/>
    ${tags.join("")}</Types>`;
  return zipFile([
    ["[Content_Types].xml", manifest],
    ["_rels/.rels", relationships([["officeDocument", main]])],
    ...parts,
  ]);
}

type Cell = string | number | { dollars: number };
type Sheet = { name: string; columnWidths: number[]; header: string[]; rows: Cell[][] };

function sheetXml(sheet: Sheet) {
  const columns = sheet.columnWidths.map(
    (width, i) => `<col min="${i + 1}" max="${i + 1}" width="${width}" customWidth="1"/>`,
  );
  const rows = [sheet.header, ...sheet.rows].map((row, i) => {
    const cells = row.map((value, j) => {
      if (j >= 26) throw new Error("The sample sheets use columns A through Z");
      const address = String.fromCharCode(65 + j) + (i + 1);
      if (typeof value === "string")
        return `<c r="${address}" t="inlineStr" s="${i === 0 ? 1 : 0}"><is><t>${escape(value)}</t></is></c>`;
      const dollars = typeof value === "object";
      return `<c r="${address}" s="${dollars ? 2 : 0}"><v>${dollars ? value.dollars : value}</v></c>`;
    });
    return `<row r="${i + 1}">${cells.join("")}</row>`;
  });
  return `<worksheet xmlns="${sheetNS}"><cols>${columns.join("")}</cols><sheetData>${rows.join("")}</sheetData></worksheet>`;
}

export function workbookFile(sheets: Sheet[]) {
  const main = "xl/workbook.xml";
  const types: [string, string][] = [
    [main, "spreadsheetml.sheet.main"],
    ["xl/styles.xml", "spreadsheetml.styles"],
  ];
  const parts: Part[] = [["xl/styles.xml", template("styles.xml")]];
  const links: [string, string][] = [];
  const names = sheets.map((sheet, i) => {
    const part = `worksheets/sheet${i + 1}.xml`;
    links.push(["worksheet", part]);
    types.push(["xl/" + part, "spreadsheetml.worksheet"]);
    parts.push(["xl/" + part, sheetXml(sheet)]);
    return `<sheet name="${escape(sheet.name)}" sheetId="${i + 1}" r:id="rId${i + 1}"/>`;
  });
  links.push(["styles", "styles.xml"]);
  parts.push(
    ["xl/_rels/workbook.xml.rels", relationships(links)],
    [
      main,
      `<workbook xmlns="${sheetNS}" xmlns:r="${rel}"><sheets>${names.join("")}</sheets></workbook>`,
    ],
  );
  return office(main, parts, types);
}

export type HexColour = `#${string}`;
export type DeckBox = { xPt: number; yPt: number; widthPt: number; heightPt: number };
export type DeckShape = DeckBox &
  (
    | { kind: "box"; colour: HexColour }
    | { kind: "picture"; picture: number }
    | {
        kind: "words";
        text: string;
        typeface: string;
        sizePt: number;
        bold: boolean;
        colour: HexColour;
        align: "left" | "center";
      }
  );
export type Deck = {
  widthPt: number;
  heightPt: number;
  typeface: string;
  ground: HexColour;
  accent: HexColour;
  pictures: { format: "png" | "jpeg"; bytes: Buffer }[];
  slides: { ground?: HexColour; shapes: DeckShape[] }[];
};

const emu = (pt: number) => Math.round(pt * 12700);
const colour = (hex: HexColour) => hex.slice(1).toUpperCase();
const fill = (hex: HexColour) => `<a:solidFill><a:srgbClr val="${colour(hex)}"/></a:solidFill>`;

function shapeXml(shape: DeckShape, id: number, links: [string, string][], media: string[]) {
  const geometry = `<a:xfrm><a:off x="${emu(shape.xPt)}" y="${emu(shape.yPt)}"/><a:ext cx="${emu(shape.widthPt)}" cy="${emu(shape.heightPt)}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom>`;
  const identity = `<p:cNvPr id="${id}" name="${shape.kind} ${id}"/>`;
  if (shape.kind === "picture") {
    const image = media[shape.picture];
    if (!image) throw new Error(`Missing deck image ${shape.picture}`);
    const ref = links.push(["image", "../" + image]);
    return `<p:pic><p:nvPicPr>${identity}<p:cNvPicPr/><p:nvPr/></p:nvPicPr>
      <p:blipFill><a:blip r:embed="rId${ref}"/><a:stretch><a:fillRect/></a:stretch></p:blipFill>
      <p:spPr>${geometry}</p:spPr></p:pic>`;
  }
  const words = shape.kind === "words";
  const body = words
    ? `<p:txBody><a:bodyPr wrap="none" lIns="0" tIns="0" rIns="0" bIns="0" anchor="ctr"/><a:lstStyle/>
    <a:p><a:pPr algn="${shape.align === "center" ? "ctr" : "l"}"/><a:r>
    <a:rPr lang="en-US" sz="${Math.round(shape.sizePt * 100)}" b="${Number(shape.bold)}">${fill(shape.colour)}<a:latin typeface="${escape(shape.typeface)}"/></a:rPr>
    <a:t>${escape(shape.text)}</a:t></a:r></a:p></p:txBody>`
    : "";
  return `<p:sp><p:nvSpPr>${identity}<p:cNvSpPr txBox="${Number(words)}"/><p:nvPr/></p:nvSpPr>
    <p:spPr>${geometry}${words ? "<a:noFill/>" : fill(shape.colour)}</p:spPr>${body}</p:sp>`;
}

export function deckFile(deck: Deck) {
  const ns = `xmlns:a="${schema}/drawingml/2006/main" xmlns:r="${rel}" xmlns:p="${schema}/presentationml/2006/main"`;
  const main = "ppt/presentation.xml";
  const master = "slideMasters/slideMaster1.xml";
  const layout = "slideLayouts/slideLayout1.xml";
  const theme = "theme/theme1.xml";
  const types: [string, string][] = [
    [main, "presentationml.presentation.main"],
    ["ppt/" + master, "presentationml.slideMaster"],
    ["ppt/" + layout, "presentationml.slideLayout"],
    ["ppt/" + theme, "theme"],
  ];
  const parts: Part[] = [
    ["ppt/" + master, template("slideMaster1.xml").replace("{ground}", colour(deck.ground))],
    ["ppt/" + layout, template("slideLayout1.xml")],
    [
      "ppt/" + theme,
      template("theme1.xml")
        .replace("{accent}", colour(deck.accent))
        .replaceAll("{typeface}", escape(deck.typeface)),
    ],
    [
      "ppt/slideMasters/_rels/slideMaster1.xml.rels",
      relationships([
        ["slideLayout", "../" + layout],
        ["theme", "../" + theme],
      ]),
    ],
    [
      "ppt/slideLayouts/_rels/slideLayout1.xml.rels",
      relationships([["slideMaster", "../" + master]]),
    ],
  ];
  const media = deck.pictures.map((picture, i) => {
    const name = `media/image${i + 1}.${picture.format}`;
    parts.push(["ppt/" + name, picture.bytes]);
    return name;
  });
  const links: [string, string][] = [
    ["slideMaster", master],
    ["theme", theme],
  ];
  const ids = deck.slides.map((slide, i) => {
    const file = `slide${i + 1}.xml`;
    const ref = links.push(["slide", "slides/" + file]);
    const assets: [string, string][] = [["slideLayout", "../" + layout]];
    const shapes = slide.shapes.map((shape, j) => shapeXml(shape, j + 2, assets, media)).join("");
    const xml = `<p:sld ${ns}><p:cSld><p:bg><p:bgPr>${fill(slide.ground ?? deck.ground)}<a:effectLst/></p:bgPr></p:bg>
      <p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>
      ${shapes}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>`;
    types.push(["ppt/slides/" + file, "presentationml.slide"]);
    parts.push(
      ["ppt/slides/" + file, xml],
      ["ppt/slides/_rels/" + file + ".rels", relationships(assets)],
    );
    return `<p:sldId id="${256 + i}" r:id="rId${ref}"/>`;
  });
  parts.push(
    ["ppt/_rels/presentation.xml.rels", relationships(links)],
    [
      main,
      `<p:presentation ${ns}>
    <p:sldMasterIdLst><p:sldMasterId id="2147483648" r:id="rId1"/></p:sldMasterIdLst>
    <p:sldIdLst>${ids.join("")}</p:sldIdLst><p:sldSz cx="${emu(deck.widthPt)}" cy="${emu(deck.heightPt)}"/>
    <p:notesSz cx="6858000" cy="9144000"/></p:presentation>`,
    ],
  );
  return office(main, parts, types);
}
