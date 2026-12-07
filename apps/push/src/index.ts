import {
  buildAppleRequest,
  importApnsKey,
  makeJwt,
  parsePush,
  readAppleAnswer,
  type Answer,
  type Push,
} from "./push";

export interface Env {
  APNS_TOPIC: string;
  APNS_TEAM_ID: string;
  // Secrets, absent until someone sets them by hand. Apple gives a key for one app either for
  // its real service or for its test one, so there is a pair for each.
  APNS_KEY?: string;
  APNS_KEY_ID?: string;
  APNS_SANDBOX_KEY?: string;
  APNS_SANDBOX_KEY_ID?: string;
  SENDS: RateLimit;
  SENDERS: RateLimit;
}

type Keys = { key: string; keyId: string };

const BODY_MAX = 8192;
// Apple refuses a token made less than 20 minutes after the last one, or older than 60.
const JWT_LIFE = 45 * 60;

// One for each key, by its id.
const cachedJwts = new Map<string, { jwt: string; madeAt: number }>();

export default {
  async fetch(request: Request, env: Env): Promise<Response> {
    const { pathname } = new URL(request.url);
    if (request.method !== "POST" || pathname !== "/v1/send")
      return json(404, { error: "not-found" });
    const answer = await send(request, env);
    return json(answer.status, answer.body);
  },
} satisfies ExportedHandler<Env>;

async function send(request: Request, env: Env): Promise<Answer> {
  const text = await readBody(request);
  const push = text === null ? null : parsePush(text);
  if (!push) return { status: 400, body: { error: "bad-request" } };
  const keys = readKeys(env, push.sandbox);
  if (!keys) return { status: 503, body: { error: "not-set-up" } };
  const from = request.headers.get("cf-connecting-ip") ?? "unknown";
  const sender = await env.SENDERS.limit({ key: from });
  const { success } = await env.SENDS.limit({ key: push.token });
  if (!sender.success || !success) return { status: 429, body: { error: "slow-down" } };
  const now = Math.floor(Date.now() / 1000);
  const jwt = await currentJwt(env.APNS_TEAM_ID, keys, now);
  if (jwt === null) return { status: 503, body: { error: "not-set-up" } };
  return askApple(push, env.APNS_TOPIC, jwt, now);
}

/** The key for Apple's test service or its real one. */
function readKeys(env: Env, sandbox: boolean): Keys | null {
  const key = sandbox ? env.APNS_SANDBOX_KEY : env.APNS_KEY;
  const keyId = sandbox ? env.APNS_SANDBOX_KEY_ID : env.APNS_KEY_ID;
  return key && keyId ? { key, keyId } : null;
}

/** The body as text, or null when it is missing or longer than the API allows. */
async function readBody(request: Request): Promise<string | null> {
  if (!request.body) return null;
  const bytes = new Uint8Array(BODY_MAX);
  let size = 0;
  // Read piece by piece, so a huge body is dropped without being held in memory.
  for await (const chunk of request.body) {
    if (size + chunk.byteLength > BODY_MAX) return null;
    bytes.set(chunk, size);
    size += chunk.byteLength;
  }
  return new TextDecoder().decode(bytes.subarray(0, size));
}

/** The token for Apple, made once and reused. Null when the key in the secret can't be read. */
async function currentJwt(teamId: string, keys: Keys, now: number): Promise<string | null> {
  const cached = cachedJwts.get(keys.keyId);
  if (cached && now - cached.madeAt < JWT_LIFE) return cached.jwt;
  try {
    const key = await importApnsKey(keys.key);
    const jwt = await makeJwt(key, keys.keyId, teamId, now);
    cachedJwts.set(keys.keyId, { jwt, madeAt: now });
    return jwt;
  } catch {
    console.error("The key in the secret is not one Apple's token can be signed with");
    return null;
  }
}

async function askApple(push: Push, topic: string, jwt: string, now: number): Promise<Answer> {
  const { url, headers, body } = buildAppleRequest(push, topic, jwt, now);
  try {
    const response = await fetch(url, { method: "POST", headers, body });
    const answer = readAppleAnswer(response.status, await response.text());
    // The log names Apple's reason and never the token or the sealed part.
    if (answer.status === 502) console.error("Apple refused a push", response.status, answer.body);
    return answer;
  } catch {
    console.error("Apple could not be reached");
    return { status: 502, body: { error: "apple", reason: "unreachable" } };
  }
}

function json(status: number, body: object): Response {
  return Response.json(body, { status });
}
