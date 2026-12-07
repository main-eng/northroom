# Northroom push relay

A Cloudflare Worker at `push.northroom.com` that passes a notification from a person's computer
to Apple's push service (APNs) for the Northroom iPhone app. The computer has no Apple key; this
Worker holds it.

The Worker sees only a device token and a sealed blob. It can't read the blob: it wraps it in a
fixed payload, and the phone opens it in a notification service extension. It logs neither.

## API

`POST /v1/send` with a JSON body of at most 8 KB:

```json
{ "token": "<hex device token>", "sandbox": false, "sealed": "<base64>", "collapse": "<optional>" }
```

| Field      | Rule                                                  |
| ---------- | ----------------------------------------------------- |
| `token`    | 64 to 200 hex characters                              |
| `sandbox`  | `true` for Apple's sandbox, `false` for production    |
| `sealed`   | Standard base64 with padding, at most 3000 characters |
| `collapse` | Optional. 1 to 64 characters of `A-Z a-z 0-9 _ -`     |

No other field is allowed.

| Answer                                 | When                                                  |
| -------------------------------------- | ----------------------------------------------------- |
| `200 {"ok":true}`                      | Apple took the push                                   |
| `400 {"error":"bad-request"}`          | The body doesn't fit the rules above                  |
| `410 {"error":"gone"}`                 | The token is dead. Forget it                          |
| `429 {"error":"slow-down"}`            | More than 30 pushes a minute for one token            |
| `502 {"error":"apple","reason":"..."}` | Apple refused; `reason` is Apple's, or `unreachable`  |
| `503 {"error":"not-set-up"}`           | A secret is missing, or `APNS_KEY` isn't a usable key |
| `404 {"error":"not-found"}`            | Anything but `POST /v1/send`                          |

The payload Apple gets is always:

```json
{
  "aps": {
    "alert": { "title": "Northroom", "body": "Something is waiting on your computer." },
    "mutable-content": 1,
    "sound": "default"
  },
  "sealed": "<the sealed string>"
}
```

## Secrets

The secrets are set by hand, once. They are not in `wrangler.jsonc`. Apple gives a key that is for one app either for its real service or for its test one (the one an app run from Xcode uses), so there is a pair for each: `APNS_KEY` and `APNS_KEY_ID` for the real service, `APNS_SANDBOX_KEY` and `APNS_SANDBOX_KEY_ID` for the test one. A push for a service with no pair is answered `503`.

```bash
bunx wrangler secret put APNS_KEY_ID   # the 10-character Key ID of the APNs key
bunx wrangler secret put APNS_KEY < AuthKey_XXXXXXXXXX.p8   # the whole .p8 file
```

The team ID and the app's bundle ID are plain `vars` in `wrangler.jsonc`.

## Check and deploy

```bash
bun install
bunx vitest run
bunx tsc --noEmit
bunx wrangler deploy
```
