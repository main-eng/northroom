import { afterEach, describe, expect, it, vi } from "vitest";
import worker, { type Env } from "../src/index";

const token = "ab".repeat(32);
const body = JSON.stringify({ token, sandbox: true, sealed: "c2VhbGVkIGJ5dGVz" });

async function testKey(): Promise<string> {
  const algorithm = { name: "ECDSA", namedCurve: "P-256" };
  const pair = (await crypto.subtle.generateKey(algorithm, true, [
    "sign",
    "verify",
  ])) as CryptoKeyPair;
  const der = (await crypto.subtle.exportKey("pkcs8", pair.privateKey)) as ArrayBuffer;
  const base64 = btoa(String.fromCharCode(...new Uint8Array(der)));
  return `-----BEGIN PRIVATE KEY-----\n${base64}\n-----END PRIVATE KEY-----`;
}

async function env(over: Partial<Env> = {}): Promise<Env> {
  return {
    APNS_TOPIC: "com.northroom.phone",
    APNS_TEAM_ID: "QDZK6HKUZZ",
    APNS_SANDBOX_KEY: await testKey(),
    APNS_SANDBOX_KEY_ID: "KEY1234567",
    SENDS: { limit: async () => ({ success: true }) },
    SENDERS: { limit: async () => ({ success: true }) },
    ...over,
  };
}

function post(text: string, path = "/v1/send"): Request {
  return new Request(`https://push.northroom.com${path}`, { method: "POST", body: text });
}

/** Stands in for Apple, and keeps what the Worker sent it. */
function apple(status: number, text = "") {
  const calls: { url: string; headers: Record<string, string> }[] = [];
  vi.stubGlobal("fetch", async (url: string, init: { headers: Record<string, string> }) => {
    calls.push({ url, headers: init.headers });
    return new Response(text, { status });
  });
  return calls;
}

async function answer(response: Response) {
  return { status: response.status, body: await response.json() };
}

afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe("the Worker", () => {
  it("answers 404 to anything but POST /v1/send", async () => {
    const get = new Request("https://push.northroom.com/v1/send");
    expect((await worker.fetch(get, await env())).status).toBe(404);
    expect((await worker.fetch(post(body, "/v1/other"), await env())).status).toBe(404);
  });

  it("answers 503 until both secrets are set", async () => {
    const response = await worker.fetch(post(body), await env({ APNS_SANDBOX_KEY: undefined }));
    expect(await answer(response)).toEqual({ status: 503, body: { error: "not-set-up" } });
  });

  it("answers 503 for Apple's real service when only the test service has a key", async () => {
    const real = JSON.stringify({ token, sandbox: false, sealed: "c2VhbGVkIGJ5dGVz" });
    const response = await worker.fetch(post(real), await env());
    expect(await answer(response)).toEqual({ status: 503, body: { error: "not-set-up" } });
  });

  it("answers 503 when the key is not a key", async () => {
    vi.spyOn(console, "error").mockImplementation(() => {});
    const response = await worker.fetch(post(body), await env({ APNS_SANDBOX_KEY: "nonsense" }));
    expect(await answer(response)).toEqual({ status: 503, body: { error: "not-set-up" } });
  });

  it("answers 400 to a body that does not fit", async () => {
    const response = await worker.fetch(post("{}"), await env());
    expect(await answer(response)).toEqual({ status: 400, body: { error: "bad-request" } });
  });

  it("answers 400 to a body over 8 KB", async () => {
    const padded = body + " ".repeat(8193 - body.length);
    const response = await worker.fetch(post(padded), await env());
    expect(await answer(response)).toEqual({ status: 400, body: { error: "bad-request" } });
  });

  it("answers 429 when the token is over its limit, counting by token", async () => {
    const keys: string[] = [];
    const limit = async ({ key }: { key: string }) => (keys.push(key), { success: false });
    const response = await worker.fetch(post(body), await env({ SENDS: { limit } }));
    expect(await answer(response)).toEqual({ status: 429, body: { error: "slow-down" } });
    expect(keys).toEqual([token]);
  });

  it("answers 429 when one address sends too much, whatever tokens it names", async () => {
    const calls = apple(200);
    const keys: string[] = [];
    const limit = async ({ key }: { key: string }) => (keys.push(key), { success: false });
    const request = post(body);
    request.headers.set("cf-connecting-ip", "203.0.113.7");
    const response = await worker.fetch(request, await env({ SENDERS: { limit } }));
    expect(await answer(response)).toEqual({ status: 429, body: { error: "slow-down" } });
    expect(keys).toEqual(["203.0.113.7"]);
    expect(calls).toEqual([]);
  });

  it("sends to Apple and passes on its answer, reusing the token it signed", async () => {
    const calls = apple(200);
    const first = await worker.fetch(post(body), await env());
    await worker.fetch(post(body), await env());
    expect(await answer(first)).toEqual({ status: 200, body: { ok: true } });
    expect(calls[0].url).toBe(`https://api.sandbox.push.apple.com/3/device/${token}`);
    expect(calls[0].headers.authorization).toMatch(/^bearer [\w-]+\.[\w-]+\.[\w-]+$/);
    expect(calls[1].headers.authorization).toBe(calls[0].headers.authorization);
  });

  it("answers 410 when Apple says the token is dead", async () => {
    apple(410, '{"reason":"Unregistered"}');
    const response = await worker.fetch(post(body), await env());
    expect(await answer(response)).toEqual({ status: 410, body: { error: "gone" } });
  });

  it("answers 502 with Apple's reason, and logs neither the token nor the sealed part", async () => {
    const logged = vi.spyOn(console, "error").mockImplementation(() => {});
    apple(403, '{"reason":"InvalidProviderToken"}');
    const response = await worker.fetch(post(body), await env());
    expect(await answer(response)).toEqual({
      status: 502,
      body: { error: "apple", reason: "InvalidProviderToken" },
    });
    const text = JSON.stringify(logged.mock.calls);
    expect(text).not.toContain(token);
    expect(text).not.toContain("c2VhbGVkIGJ5dGVz");
  });

  it("answers 502 when Apple can't be reached", async () => {
    vi.spyOn(console, "error").mockImplementation(() => {});
    vi.stubGlobal("fetch", async () => Promise.reject(new Error("no route")));
    const response = await worker.fetch(post(body), await env());
    expect(await answer(response)).toEqual({
      status: 502,
      body: { error: "apple", reason: "unreachable" },
    });
  });
});
