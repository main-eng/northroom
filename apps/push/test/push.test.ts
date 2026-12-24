import { describe, expect, it } from "vitest";
import { buildAppleRequest, importApnsKey, makeJwt, parsePush, readAppleAnswer } from "../src/push";

const token = "ab".repeat(32);
const sealed = "c2VhbGVkIGJ5dGVz";
const good = { token, sandbox: true, sealed };

function parse(body: unknown) {
  return parsePush(JSON.stringify(body));
}

function fromBase64Url(text: string): Uint8Array {
  const base64 = text.replace(/-/g, "+").replace(/_/g, "/");
  return Uint8Array.from(atob(base64), (char) => char.charCodeAt(0));
}

function toPem(der: ArrayBuffer): string {
  const base64 = btoa(String.fromCharCode(...new Uint8Array(der)));
  const lines = base64.match(/.{1,64}/g)!.join("\n");
  return `-----BEGIN PRIVATE KEY-----\n${lines}\n-----END PRIVATE KEY-----\n`;
}

describe("parsePush", () => {
  it("takes a body that fits", () => {
    expect(parse(good)).toEqual(good);
    expect(parse({ ...good, sandbox: false, collapse: "session_1-a" })).toEqual({
      ...good,
      sandbox: false,
      collapse: "session_1-a",
    });
  });

  it("takes the longest token, sealed part and collapse id", () => {
    const longest = { token: "a".repeat(200), sandbox: false, sealed: "A".repeat(3000) };
    expect(parse({ ...longest, collapse: "c".repeat(64) })).not.toBeNull();
  });

  it("takes each level", () => {
    for (const level of ["alarm", "important", "quiet"])
      expect(parse({ ...good, level })).toEqual({ ...good, level });
  });

  it("lower-cases the token", () => {
    expect(parse({ ...good, token: token.toUpperCase() })?.token).toBe(token);
  });

  it.each([
    ["text that is not JSON", "{"],
    ["an array", "[]"],
    ["null", "null"],
    ["a string", '"send"'],
  ])("refuses %s", (_name, text) => {
    expect(parsePush(text)).toBeNull();
  });

  it.each([
    ["no token", { sandbox: true, sealed }],
    ["a short token", { ...good, token: "a".repeat(63) }],
    ["a long token", { ...good, token: "a".repeat(201) }],
    ["a token that is not hex", { ...good, token: "g".repeat(64) }],
    ["a token with a path in it", { ...good, token: `${"a".repeat(64)}/../x` }],
    ["a token that is a number", { ...good, token: 1 }],
    ["no sandbox", { token, sealed }],
    ["a sandbox that is not true or false", { ...good, sandbox: "true" }],
    ["no sealed part", { token, sandbox: true }],
    ["an empty sealed part", { ...good, sealed: "" }],
    ["a sealed part that is too long", { ...good, sealed: "A".repeat(3004) }],
    ["a sealed part that is not base64", { ...good, sealed: "not base64!!" }],
    ["a sealed part with the padding missing", { ...good, sealed: "YWI" }],
    ["an empty collapse id", { ...good, collapse: "" }],
    ["a long collapse id", { ...good, collapse: "c".repeat(65) }],
    ["a collapse id with a space", { ...good, collapse: "a b" }],
    ["a collapse id that is null", { ...good, collapse: null }],
    ["a level the API does not have", { ...good, level: "critical" }],
    ["a level that is null", { ...good, level: null }],
    ["a field the API does not have", { ...good, title: "hello" }],
  ])("refuses %s", (_name, body) => {
    expect(parse(body)).toBeNull();
  });
});

describe("buildAppleRequest", () => {
  const now = 1_800_000_000;

  it("sends a sandbox token to Apple's sandbox", () => {
    const request = buildAppleRequest(good, "com.northroom.phone", "jwt", now);
    expect(request.url).toBe(`https://api.sandbox.push.apple.com/3/device/${token}`);
    expect(request.headers).toEqual({
      "authorization": "bearer jwt",
      "apns-topic": "com.northroom.phone",
      "apns-push-type": "alert",
      "apns-priority": "10",
      "apns-expiration": "1800003600",
    });
  });

  it("sends any other token to production, with the collapse id", () => {
    const push = { ...good, sandbox: false, collapse: "session-1" };
    const request = buildAppleRequest(push, "com.northroom.phone", "jwt", now);
    expect(request.url).toBe(`https://api.push.apple.com/3/device/${token}`);
    expect(request.headers["apns-collapse-id"]).toBe("session-1");
  });

  it("wraps the sealed part in the fixed payload", () => {
    const request = buildAppleRequest(good, "com.northroom.phone", "jwt", now);
    expect(request.body).toBe(
      '{"aps":{"alert":{"title":"Northroom","body":"Something is waiting on your computer."},' +
        `"mutable-content":1,"sound":"default"},"sealed":"${sealed}"}`,
    );
  });

  it.each([
    ["alarm", "time-sensitive", "default", "10"],
    ["important", "time-sensitive", "default", "10"],
    ["quiet", "passive", undefined, "5"],
  ] as const)("asks Apple to show %s as %s", (level, interruption, sound, priority) => {
    const request = buildAppleRequest({ ...good, level }, "com.northroom.phone", "jwt", now);
    const { aps } = JSON.parse(request.body);
    expect(aps["interruption-level"]).toBe(interruption);
    expect(aps.sound).toBe(sound);
    expect(request.headers["apns-priority"]).toBe(priority);
  });

  it("stays under Apple's 4 KB limit with the longest sealed part", () => {
    const push = { ...good, sealed: "A".repeat(3000), level: "important" as const };
    expect(buildAppleRequest(push, "com.northroom.phone", "jwt", now).body.length).toBeLessThan(
      4096,
    );
  });
});

describe("readAppleAnswer", () => {
  it("says ok when Apple takes the push", () => {
    expect(readAppleAnswer(200, "")).toEqual({ status: 200, body: { ok: true } });
  });

  it.each([
    [410, '{"reason":"Unregistered","timestamp":1}'],
    [400, '{"reason":"BadDeviceToken"}'],
    [400, '{"reason":"DeviceTokenNotForTopic"}'],
  ])("says gone when Apple answers %i %s", (status, body) => {
    expect(readAppleAnswer(status, body)).toEqual({ status: 410, body: { error: "gone" } });
  });

  it.each([
    [400, '{"reason":"PayloadEmpty"}', "PayloadEmpty"],
    [403, '{"reason":"ExpiredProviderToken"}', "ExpiredProviderToken"],
    [429, '{"reason":"TooManyRequests"}', "TooManyRequests"],
    [500, "<html>", "unknown"],
    [503, '{"reason":7}', "unknown"],
  ])("passes on Apple's reason for %i %s", (status, body, reason) => {
    expect(readAppleAnswer(status, body)).toEqual({
      status: 502,
      body: { error: "apple", reason },
    });
  });
});

describe("makeJwt", () => {
  it("signs a token Apple can check with the public key", async () => {
    const algorithm = { name: "ECDSA", namedCurve: "P-256" };
    const pair = (await crypto.subtle.generateKey(algorithm, true, [
      "sign",
      "verify",
    ])) as CryptoKeyPair;
    const pem = toPem((await crypto.subtle.exportKey("pkcs8", pair.privateKey)) as ArrayBuffer);

    const jwt = await makeJwt(await importApnsKey(pem), "KEY1234567", "QDZK6HKUZZ", 1_800_000_000);

    const [header, claims, signature] = jwt.split(".");
    const decode = (part: string) => JSON.parse(new TextDecoder().decode(fromBase64Url(part)));
    expect(jwt).toMatch(/^[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+$/);
    expect(decode(header)).toEqual({ alg: "ES256", kid: "KEY1234567" });
    expect(decode(claims)).toEqual({ iss: "QDZK6HKUZZ", iat: 1_800_000_000 });
    expect(fromBase64Url(signature)).toHaveLength(64);
    const signed = new TextEncoder().encode(`${header}.${claims}`);
    const verify = { name: "ECDSA", hash: "SHA-256" };
    expect(
      await crypto.subtle.verify(verify, pair.publicKey, fromBase64Url(signature), signed),
    ).toBe(true);
  });
});
