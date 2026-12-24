// Sends notices as a program of the person's would (docs/phone-link.md, Notices from programs),
// to every phone paired with the Northroom whose data is in the folder given.
//
// Usage: bun apps/ios/scripts/program-notice.ts <data folder> <level> <title> [<body>] [<link>]
//        bun apps/ios/scripts/program-notice.ts <data folder> --serve <port>
//
// `--serve` sends one for each `GET /?level=…&title=…&body=…&link=…&id=…`, which is how a UI
// test asks for one (`ProgramNoticeTests`).
import { hkdfSync } from "node:crypto";
import { readFileSync } from "node:fs";
import { join } from "node:path";

type Notify = { token: string; sandbox: boolean; key: string };
type Words = { id: string; level: string; title: string; body: string; link?: string };

const RELAY = process.env.NR_PUSH_RELAY ?? "https://push.northroom.com/v1/send";
const [folder, level, ...rest] = process.argv.slice(2);
if (!folder || !level) throw new Error("usage: program-notice.ts <data folder> <level> <title>");

function phones(): Notify[] {
  const kept = JSON.parse(readFileSync(join(folder, "phone-link.json"), "utf8"));
  return kept.devices.flatMap((device: { notify?: Notify }) => device.notify ?? []);
}

async function seal(words: Words, phoneKey: string): Promise<string> {
  const from = Buffer.from(phoneKey, "hex");
  const raw = hkdfSync("sha256", from, "", "northroom program notice", 32);
  const key = await crypto.subtle.importKey("raw", raw, "AES-GCM", false, ["encrypt"]);
  const iv = crypto.getRandomValues(new Uint8Array(12));
  const plain = new TextEncoder().encode(JSON.stringify(words));
  const sealed = await crypto.subtle.encrypt({ name: "AES-GCM", iv }, key, plain);
  return Buffer.concat([iv, new Uint8Array(sealed)]).toString("base64");
}

async function send(words: Words): Promise<string> {
  const collapse = new Bun.CryptoHasher("sha256").update(words.id).digest("hex").slice(0, 32);
  const answers = phones().map(async ({ token, sandbox, key }) => {
    const sealed = await seal(words, key);
    const body = JSON.stringify({ token, sandbox, sealed, collapse, level: words.level });
    const answer = await fetch(RELAY, { method: "POST", body });
    return `${answer.status} ${await answer.text()}`;
  });
  return (await Promise.all(answers)).join("\n") || "no phone takes notices";
}

function words(from: Record<string, string>): Words {
  const { id = crypto.randomUUID(), level = "important", title = "Test", body = "", link } = from;
  return { id, level, title, body, link };
}

if (level === "--serve") {
  Bun.serve({
    port: Number(rest[0]),
    hostname: "127.0.0.1",
    fetch: async (request) => {
      const said = await send(words(Object.fromEntries(new URL(request.url).searchParams)));
      console.log(said);
      return new Response(said);
    },
  });
} else {
  const [title, body, link] = rest;
  console.log(await send(words({ level, title, ...(body && { body }), ...(link && { link }) })));
}
