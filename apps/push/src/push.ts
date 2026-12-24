// The parts of the relay that need no network: checking the body, building Apple's request,
// reading Apple's answer, and signing the token Apple asks for.

export type Push = {
  token: string;
  sandbox: boolean;
  sealed: string;
  collapse?: string;
  level?: Level;
};

/** How loud a notice is. One with no level is shown as Apple shows any. */
export type Level = "alarm" | "important" | "quiet";

export type AppleRequest = {
  url: string;
  headers: Record<string, string>;
  body: string;
};

export type Answer = {
  status: number;
  body: { ok: true } | { error: string; reason?: string };
};

const KEYS = new Set(["token", "sandbox", "sealed", "collapse", "level"]);
const LEVELS = new Set<unknown>(["alarm", "important", "quiet"]);
const TOKEN = /^[0-9a-f]{64,200}$/;
const SEALED = /^(?:[A-Za-z0-9+/]{4})*(?:[A-Za-z0-9+/]{2}==|[A-Za-z0-9+/]{3}=)?$/;
const COLLAPSE = /^[A-Za-z0-9_-]{1,64}$/;
const SEALED_MAX = 3000;
const EXPIRES_AFTER = 3600;
// Apple says these when a token will never work again for this app.
const DEAD_TOKEN_REASONS = new Set(["BadDeviceToken", "DeviceTokenNotForTopic"]);

/** The push a request body asks for, or null when the body does not fit the API. */
export function parsePush(text: string): Push | null {
  const body = parseObject(text);
  if (!body || !Object.keys(body).every((key) => KEYS.has(key))) return null;
  const { sandbox, sealed, collapse, level } = body;
  // Lower case, so one device is one rate limit key however the sender spells its token.
  const token = typeof body.token === "string" ? body.token.toLowerCase() : "";
  if (!TOKEN.test(token) || typeof sandbox !== "boolean" || !isSealed(sealed)) return null;
  if (collapse !== undefined && !isCollapse(collapse)) return null;
  if (level !== undefined && !isLevel(level)) return null;
  return { token, sandbox, sealed, ...(collapse && { collapse }), ...(level && { level }) };
}

function isCollapse(value: unknown): value is string {
  return typeof value === "string" && COLLAPSE.test(value);
}

function isLevel(value: unknown): value is Level {
  return LEVELS.has(value);
}

function parseObject(text: string): Record<string, unknown> | null {
  try {
    const value: unknown = JSON.parse(text);
    const isObject = typeof value === "object" && value !== null && !Array.isArray(value);
    return isObject ? (value as Record<string, unknown>) : null;
  } catch {
    return null;
  }
}

function isSealed(value: unknown): value is string {
  return (
    typeof value === "string" &&
    value.length > 0 &&
    value.length <= SEALED_MAX &&
    SEALED.test(value)
  );
}

/** What to send Apple for one push. `now` is in seconds. */
export function buildAppleRequest(
  push: Push,
  topic: string,
  jwt: string,
  now: number,
): AppleRequest {
  const host = push.sandbox ? "api.sandbox.push.apple.com" : "api.push.apple.com";
  const headers: Record<string, string> = {
    "authorization": `bearer ${jwt}`,
    "apns-topic": topic,
    "apns-push-type": "alert",
    // 5 lets Apple wait for a moment that spares the battery, which only a quiet one can.
    "apns-priority": push.level === "quiet" ? "5" : "10",
    "apns-expiration": String(now + EXPIRES_AFTER),
  };
  if (push.collapse !== undefined) headers["apns-collapse-id"] = push.collapse;
  return {
    url: `https://${host}/3/device/${push.token}`,
    headers,
    body: applePayload(push),
  };
}

// The words are the same for every push: the phone swaps in the real ones after it opens the
// sealed part, and shows these only when it can't.
function applePayload({ sealed, level }: Push): string {
  return JSON.stringify({
    "aps": {
      "alert": { "title": "Northroom", "body": "Something is waiting on your computer." },
      "mutable-content": 1,
      ...(level !== "quiet" && { "sound": "default" }),
      // The phone rings for an alarm itself. Until it has, it is as loud as Apple lets a push be.
      ...(level && { "interruption-level": level === "quiet" ? "passive" : "time-sensitive" }),
    },
    sealed,
  });
}

/** Our answer to the computer, from Apple's status and response body. */
export function readAppleAnswer(status: number, body: string): Answer {
  if (status === 200) return { status: 200, body: { ok: true } };
  const reason = appleReason(body);
  const dead = status === 410 || (status === 400 && DEAD_TOKEN_REASONS.has(reason));
  if (dead) return { status: 410, body: { error: "gone" } };
  return { status: 502, body: { error: "apple", reason } };
}

function appleReason(body: string): string {
  const reason = parseObject(body)?.reason;
  return typeof reason === "string" ? reason : "unknown";
}

/** Reads the `.p8` file Apple gives out: a PKCS#8 key in PEM. */
export function importApnsKey(pem: string): Promise<CryptoKey> {
  const base64 = pem.replace(/-----[A-Z ]+-----/g, "").replace(/\s+/g, "");
  const der = Uint8Array.from(atob(base64), (char) => char.charCodeAt(0));
  const algorithm = { name: "ECDSA", namedCurve: "P-256" };
  return crypto.subtle.importKey("pkcs8", der, algorithm, false, ["sign"]);
}

/** The token that proves to Apple who is sending. `now` is in seconds. */
export async function makeJwt(
  key: CryptoKey,
  keyId: string,
  teamId: string,
  now: number,
): Promise<string> {
  const header = base64Url(encodeJson({ alg: "ES256", kid: keyId }));
  const claims = base64Url(encodeJson({ iss: teamId, iat: now }));
  const signed = new TextEncoder().encode(`${header}.${claims}`);
  // WebCrypto signs as r||s, which is the form a JWT carries.
  const signature = await crypto.subtle.sign({ name: "ECDSA", hash: "SHA-256" }, key, signed);
  return `${header}.${claims}.${base64Url(new Uint8Array(signature))}`;
}

function encodeJson(value: unknown): Uint8Array {
  return new TextEncoder().encode(JSON.stringify(value));
}

function base64Url(bytes: Uint8Array): string {
  const base64 = btoa(String.fromCharCode(...bytes));
  return base64.replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}
