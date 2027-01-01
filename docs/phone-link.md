# Phone link

How a phone, or any device, connects to a computer running Northroom: lists its running
sessions, watches one terminal, types into it, lists the drive's folders and reads its files. Anyone may build a device or a host that
speaks this. A computer is reached by its key, as below, or through SSH (see Through SSH). The rules are in `apps/native/core/src/remote/`, the connection in
`apps/native/crates/northroom-link/`, and a working device in that crate's `Client`.

Protocol number: `northroom/1`. A change an older side can't read takes the next number; adding
a message type or a field does not.

## Connection

- Each side has an Ed25519 key pair and is known by its public key (32 bytes, written as 64 hex
  digits).
- The connection is [iroh](https://iroh.computer) 1.x: QUIC, encrypted end to end between the
  two keys, direct where the networks allow it and through a relay where they don't. A relay
  sees who talks to whom and how much, never what.
- The keys of a connection are agreed with X25519 and ML-KEM-768 together (TLS 1.3's
  `X25519MLKEM768`) when both sides have it, so a link recorded today is not read by a quantum
  computer later; a side without it agrees them with X25519 alone. Northroom has it on a
  computer and on a phone. Who each side is, is still proved with its Ed25519 key, which a
  quantum computer at work during the connection could forge; none can yet.
- The ALPN is `northroom/1`.
- The device opens one bidirectional stream. Each message on it, either way, is its length as
  four bytes, big-endian, then that many bytes of UTF-8 JSON. The longest is 4 MiB, and a side
  sent a longer one ends the link, so neither sends one: Northroom's phone refuses it before it
  goes, and what it asked fails there.
- No address is published or looked up anywhere. A device dials the address its pairing link
  gave it.
- The computer listens at the same UDP port after every start: 40960 plus the first two bytes of
  its public key, big-endian, modulo 8192; at any other while another program has that one. A
  device keeps the addresses it last reached the computer at and dials those first. An address
  that no longer holds costs it the way through the relay.
- A paired device may send what it wants first right after `hello`, without waiting for `welcome`,
  where the computer's last `can` listed it.

### Lanes

A device may give some messages lanes of their own, so that none holds up what a person types.
Only for a computer whose `can` lists `lanes`; a device that opens none gets every message on
the one stream, as above. Northroom on a computer opens them, its phone does not.

- Lane 0 carries conversations' logs (`log`), lane 1 files' contents (`write`, `upload`,
  `bytes`, `scene`, `art`, `fetched`), lane 2 what terminals write (`output`). Every other message
  stays where it was, whole. Order is kept within a lane and not between two.
- Lane 2 is only for a computer whose `can` lists `output` as well; one that does not ends the link
  when it is opened. Northroom sends lane 2 before lane 0, and lane 0 before lane 1.
- Over QUIC the device opens one more bidirectional stream for each lane. Through SSH the lanes
  share the one connection.
- What goes in a lane goes in pieces. Before each are four bytes, big-endian: the highest bit
  set (a whole message's length never sets it), then three bits for the lane, four for what it
  is, and 24 for a length. `0` is a piece with more to come, `1` a message's last piece, each
  with that many bytes after it, at most 16 KiB. `2` has nothing after it and says that many
  more bytes of the other side's pieces in that lane were taken.
- A side says what it took as it takes it. The first thing a device says in a lane, which opens
  it, is that it took 0 bytes.
- A sender keeps no more on its way than the road holds: it sees from how long pieces take to be
  taken when a line forms, and sends less. How it does is its own affair (`lanes::Room`).

## Pairing

The computer shows a link as a QR code:

```
northroom://pair?key=<64 hex>&code=<code>&name=<computer's name>&relay=<relay URL>&at=<ip:port>&at=…
```

- Values are percent-encoded. `relay` is absent when the computer uses none; there are up to
  four `at`, the computer's addresses on its own networks. Skip a name you don't know.
- The code works once, for five minutes, and stops working when the computer takes the link off
  screen. On the computer the code is drawn alone, with a line around it that runs down over
  the five minutes; it goes away once a device has paired or the time is up.
- The device dials `key` at `relay` and the `at` addresses, then sends `pair`. From then on the
  computer lets that device's key in without a code, until the person forgets the device
  (Northroom > Forget Device), which also ends its links.
- On a computer, the same dialog copies its link and pastes another computer's. A pasted link is
  asked about by the computer's name before anything is dialled.

### One set of devices

A person's devices are one set. Two that pair know each other both ways from then on, and each
tells the other of the rest: a phone that reads a new computer's code tells that computer of the
laptop, and the laptop of it. So a device is paired once, with any one of the others, and **every
device in the set may do on every computer in it what a paired device may**: open its files, use
its sessions, start agents there.

`set` is an ask and a tell alike, for a side whose `can` lists `set`. The device says it once it is
linked, the computer answers with its own, and either says it again when its own changed.

```
{"type":"set",
 "members":[{"key":"<64 hex>","name":"Studio","joined":1766500000000,
             "at":{"key":"<64 hex>","relay":"https://…","direct":["192.168.1.20:41200"]}}, …],
 "gone":[{"key":"<64 hex>","when":1766500000000}, …]}
```

- `members` begins with the device that says it. The rest are in the order of their keys.
- `key` is the public key the device dials others with, by which it is let in. A computer listens
  with another, which is `at.key`. `at` is there for a computer that others may dial, with where it
  is now, so one that moved is found again as soon as any device of the set has heard of it.
- `joined` is when it was paired last, in milliseconds since 1970, and 0 for one paired before
  devices were a set.
- `gone` is who the person took out, and when. It is kept, or a device that had not heard yet would
  bring that one back. The later of `joined` and `when` holds, so pairing it again brings it back.
- A computer takes `set` only from a device it lets in, and from the computer the person just
  paired it with.
- Forgetting a device on any computer takes it out on all of them. One that is switched off hears
  so when it is next linked to any of the others, and lets the forgotten device in until then.
- A phone that forgets its last computer names itself in `gone` before it goes: paired again, it is
  another device with a key of its own.
- Two computers paired before there were sets stay as they were, one way, until either is paired
  again or a phone that knows both has reached both: nothing gets more access by an update alone.

## What a device sends

| Message                                                                 | Meaning                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| ----------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `{"type":"pair","code":"…","name":"My phone"}`                          | Pair this device. `name` is what the computer lists it as.                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| `{"type":"hello"}`                                                      | A paired device connected. Answered with `welcome`, then `sessions`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| `{"type":"watch","session":"<id>","columns":48,"lines":30}`             | Show this session's terminal, fitted to this grid (20 to 300 columns, 5 to 200 lines), until another `watch` or a `leave`.                                                                                                                                                                                                                                                                                                                                                                                                              |
| `{"type":"leave"}`                                                      | Stop watching. The terminal takes back the size of its view on the computer.                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| `{"type":"start"}`                                                      | Make a terminal at the top of the drive and start its shell. Answered with `sessions`, then `started`. With `"folder":"<id>"`, an id a `list` gave, the terminal is made in that folder: only for a computer whose `can` lists `start-in`.                                                                                                                                                                                                                                                                                              |
| `{"type":"write","file":"<id>","from":0,"data":"<base64>","last":true}` | Write a file a `list` gave. The pieces come in order from byte 0, each at most 1 MiB before base64, and the file takes them all at once after the piece with `"last":true`, which is answered with `written`. With `"was":{"size":<bytes>,"changed":<ms>}` on that piece the file takes them only while it is still that size and was last written then; otherwise it is left as it is and the answer is `kept`. A piece that can't be taken is answered with `no-file`. At most 64 MiB. Only for a computer whose `can` lists `write`. |
| `{"type":"type","session":"<id>","text":"…"}`                           | Type text, as a paste. It does not press Enter.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| `{"type":"keys","session":"<id>","text":"…"}`                           | Type text as keys pressed one after another, not as a paste.                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| `{"type":"list","folder":"<id>"}`                                       | List a folder, or the top of the drive when `folder` is absent. Answered with `folder` or `no-folder`.                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| `{"type":"read","file":"<id>","from":0,"length":1048576}`               | Read up to `length` bytes of a file from byte `from` (0 when absent). Answered with `bytes` or `no-file`.                                                                                                                                                                                                                                                                                                                                                                                                                               |
| `{"type":"read","file":"<id>","picture":2,"from":0,"length":1048576}`   | The same, of the picture numbered `picture` on the file's pages. Picture 0 of a file that is itself a picture is that picture small: a PNG at a share of its size, or the file as it is when that is light.                                                                                                                                                                                                                                                                                                                             |
| `{"type":"table","file":"<id>"}`                                        | Ask whether a file is shown as a table. Answered with `table` or `no-table`.                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| `{"type":"rows","file":"<id>","sheet":0,"from":0,"count":100}`          | Ask for up to `count` rows (at most 200) of a sheet from row `from`. The first sheet and row are 0. Answered with one `rows` or more.                                                                                                                                                                                                                                                                                                                                                                                                   |
| `{"type":"pages","file":"<id>"}`                                        | Ask whether a file is shown as pages. Answered with `pages` or `no-pages`.                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| `{"type":"page","file":"<id>","page":0,"width":390}`                    | Ask what a page draws laid out `width` points wide (100 to 4000). The first page is 0. Answered with `marks`.                                                                                                                                                                                                                                                                                                                                                                                                                           |
| `{"type":"press","session":"<id>","key":"enter"}`                       | Press one key: `enter`, `escape`, `tab`, `backspace`, `up`, `down`, `left`, `right` or `interrupt` (Control-C).                                                                                                                                                                                                                                                                                                                                                                                                                         |
| `{"type":"scroll","session":"<id>","lines":3}`                          | Move through earlier output as the computer's wheel does, towards older output when positive; at most 500 lines a message.                                                                                                                                                                                                                                                                                                                                                                                                              |

| `{"type":"follow","session":"<id>","columns":120,"lines":40}` | Follow a session as another computer's own terminal shows it: fit it to this grid, then get its output as `output`. Several sessions may be followed at once. |
| `{"type":"fit","session":"<id>","columns":100,"lines":30}` | Fit a followed session to a new grid, as the terminal showing it now is. |
| `{"type":"unfollow","session":"<id>"}` | Stop following a session. It keeps running. |
| `{"type":"input","session":"<id>","data":"<base64>"}` | Send a session bytes as if typed at its terminal: keys, pastes and mouse reports as a terminal encodes them. |
| `{"type":"log","session":"<id>","conversation":"<bridge>","from":0}` | Follow the log of the conversation a session is (its row's `bridge`), from byte `from` (see A conversation's log). Answered with `log` messages, or `no-log`. This and the next are only for a computer whose `can` lists `log`. |
| `{"type":"log-taken","session":"<id>","upto":262144}` | The device has the log up to this byte: more may come. |
| `{"type":"order","token":"…","session":"<id>","conversation":"<bridge>","line":"…"}` | Give the app's bridge that runs a session an order, as the line it reads from its terminal (`northroom_bridge::order`). Answered with a `receipt` under `token`. An order said again under a `token` already done is answered and not done again, on any link, so a device that lost the answer says it again. Only for a computer whose `can` lists `order`. |
| `{"type":"end","session":"<id>"}` | End a session: its shell ends, as when the person ends it at the computer. Answered with `sessions`. Only for a computer whose `welcome` lists `end` in `can`. |
| `{"type":"cell","file":"<id>","sheet":0,"row":4,"column":1}` | Ask what a cell of a table is typed over. Answered with `cell`. This and the five below are only for a computer whose `can` lists `change` (see Changing a file). |
| `{"type":"set-cell","file":"<id>","sheet":0,"row":4,"column":1,"text":"…"}` | Make that cell say `text`. Answered with `changed` or `unchanged`, as every message that changes a file is. |
| `{"type":"run","file":"<id>","run":"<run>"}` | Ask what a run of a document's text says, a run a `marks` named on its words. Answered with `run`. |
| `{"type":"set-run","file":"<id>","run":"<run>","text":"…"}` | Make that run say `text`. |
| `{"type":"set-field","file":"<id>","page":0,"field":2,"text":"…"}` | Fill in a field of a PDF's form that a `marks` listed: `text` for a text field, or `"checked":true` or `false` for a check box. |
| `{"type":"held","file":"<id>"}` | Ask for the text a file holds though it is not text. Answered with `held`. |
| `{"type":"set-held","file":"<id>","text":"…"}` | Make the file hold `text` in that text's place, the rest of the file as it was. |
| `{"type":"turn","file":"<id>","clockwise":true}` | Turn a picture or a film a quarter turn: to the right, or to the left when `clockwise` is false. |
| `{"type":"notify","token":"<hex>","sandbox":false,"key":"<64 hex>"}` | Send this device notices while it is not connected (see Notices). With no `token`, send none. Answered with `notifying`. Only for a computer whose `can` lists `notify`. |
| `{"type":"history","session":"<id>","count":40}` | Ask what was said in a session (see What was said in a session): its newest `count` parts (at most 100), or with `"before":<part>` the ones just before that part, or with `"from":<part>` the ones from that part on. With `"agent":"<id>"`, the log of an agent the session's agent started, which is kept no more (ADR-0026): always answered with a `no-history` that names the same `agent`. Otherwise answered with `history` or `no-history`. Only for a computer whose `can` lists `history`. |
| `{"type":"hear","session":"<id>","from":51,"count":40}` | Ask what was said in a session as `history` does, and be told each time more is, for the conversation on the device's screen: answered with `history` or `no-history` at once, and again with the last part once it has grown and those after it, or from an earlier part that is still being said in a call. One session at a time: it takes the place of the one before, and with no `session` none is heard any more. Takes `grounds` as `history` does. Only for a computer whose `can` lists `hear`. |
| `{"type":"call","token":"<uuid>","session":"<id>","conversation":"<bridge>","offer":"<sdp>"}` | Call the session's agent by its own voice (see A call). `conversation` is the session's `bridge`. Answered with a `receipt`; what connects the call comes in the `voice` of a `history`. Only for a computer whose `can` lists `call`. |
| `{"type":"hang-up","token":"<uuid>","session":"<id>","conversation":"<bridge>"}` | End the call `token`. Nothing answers it. |
| `{"type":"live","file":"<id>"}` | Run an HTML file a `list` gave as a live page whose web view is on the device (see Live pages). Answered with `live`, or `no-live` when it is no HTML file of the drive. Only for a computer whose `can` lists `live`. |
| `{"type":"fetch","live":"<live>","request":3,"url":"nr://files/a.html","range":"bytes=0-99"}` | Pass a request the live page's web view made, numbered by the device. `range` is its `Range` header, absent when it has none. Answered with `fetched`. |
| `{"type":"fetch-more","live":"<live>","request":3,"from":1048576}` | Ask for the rest of the body a `fetched` began, from byte `from`. Answered with `fetched`. |
| `{"type":"close-live","live":"<live>"}` | The live page left the screen. |
| `{"type":"blocks","file":"<id>","revision":3}` | Ask for a page (Markdown) as blocks to type in where they are laid out (see Typing in a page). With `revision`, the revision the device has: the blocks are left out when the page is as it was then. Answered with `blocks` or `no-blocks`. This and the two below are only for a computer whose `can` lists `blocks`. |
| `{"type":"edit-blocks","file":"<id>","batch":4,"steps":[…]}` | Batch `batch` of the steps typed in the page, numbered by the device from 1. Answered with `blocks`. |
| `{"type":"close-blocks","file":"<id>"}` | The page left the screen. |
| `{"type":"source","file":"<id>"}` | Ask whether a file is text with a view of its own, to show as its source (see Changing a file). Answered with `source` or `no-source`. Only for a computer whose `can` lists `source`. |
| `{"type":"chart","file":"<id>","sheet":0,"chart":1,"width":480,"height":288,"grounds":{…}}` | Ask what a chart of a sheet draws laid out this size, its data on these grounds (see Charts). Answered with `chart` or `no-chart`. Only for a computer whose `can` lists `charts`. |
| `{"type":"diagram","token":"<token>","source":"flowchart TD…","light":{"ground":"#ffffff","ink":"#000000"},"dark":{…}}` | Ask for a Mermaid diagram drawn from its source (see Diagrams). Answered with `diagram` or `no-diagram`, by `token`. Only for a computer whose `can` lists `diagrams`. |
| `{"type":"model","file":"<id>"}` | Ask whether a file is a 3D model, and for its still (see Models). Answered with `model` or `no-model`. This and the one below are only for a computer whose `can` lists `models`. |
| `{"type":"scene","file":"<id>","from":0,"length":1048576}` | Read a 3D model made ready to draw, a piece at a time (see Models). Answered with `scene` or `no-scene`. |
| `{"type":"art","name":"<name>","from":0,"length":524288}` | Read a file of the theme that `look` names, a piece at a time (see Themes). Answered with `art` or `no-art`. |
| `{"type":"colours","file":"<id>","grounds":{"light":"#ffffff","dark":"#000000"}}` | Ask for a source file shown as its text in its colours, moved to read on these grounds (see Code in its colours). Answered with `colours` or `no-colours`. Only for a computer whose `can` lists `colours`, which also takes `grounds` on `blocks` and `history`. |

A device that is not paired may send only `pair`. Anything else, or a message that can't be
read, is answered with `refused` and the link closes.

## What the computer sends

| Message                                                                                                                                     | Meaning                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| ------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `{"type":"welcome","host":"<computer's name>","version":"<its Northroom's>","can":["end","start-in","write","change","history"]}`           | The device may stay. `can` lists the messages the computer takes beyond the first set; a computer that sends no `can` is from before there were any, and takes none of them.                                                                                                                                                                                                                                                                      |
| `{"type":"refused","why":"not-paired"}`                                                                                                     | The device may not, and the link closes. `why` is `not-paired`, `taken-out`, `wrong-code` or `not-understood`. `taken-out` is said to a device the person forgot, with `when` that was, in milliseconds since 1970: the device then forgets this computer, and one that was paired later than that tries again as below; one that hears `not-paired` from a computer of its set tries again later, as that computer may not have heard of it yet. |
| `{"type":"look","light":{…},"dark":{…},"mode":"dark","moves":true,"shader":"<name>"}`                                                       | The theme (ADR-0027) for the device's light and dark looks: each `{"accent","needsYou","finished","working","idle"}`, `#rrggbb`, and `dress`, the rest of it (see Themes). Sent before the first `sessions` and whenever the theme changes. A device that does not know it passes it by.                                                                                                                                                          |
| `{"type":"sessions","sessions":[…]}`                                                                                                        | Every open terminal, most urgent first, a shell at its prompt as `idle`. Sent after `hello` and whenever it changes.                                                                                                                                                                                                                                                                                                                              |
| `{"type":"screen","session":"<id>","screen":{…}}`                                                                                           | The watched terminal's screen. Sent after `watch` and whenever it changes.                                                                                                                                                                                                                                                                                                                                                                        |
| `{"type":"gone","session":"<id>"}`                                                                                                          | The watched session ended.                                                                                                                                                                                                                                                                                                                                                                                                                        |
| `{"type":"notifying","on":true}`                                                                                                            | Whether this device is sent notices from now on, after its `notify`.                                                                                                                                                                                                                                                                                                                                                                              |
| `{"type":"history","session":"<id>","conversation":"…","from":12,"total":52,"parts":[…]}`                                                   | Parts of what was said in a session, oldest first, from part `from` of the `total` its history holds now.                                                                                                                                                                                                                                                                                                                                         |
| `{"type":"no-history","session":"<id>"}`                                                                                                    | The session has no history that can be read. Its terminal is what there is to show.                                                                                                                                                                                                                                                                                                                                                               |
| `{"type":"log","session":"<id>","conversation":"<bridge>","from":0,"size":5120,"data":"…"}`                                                 | What a followed log holds from byte `from`, of the `size` it has now (see A conversation's log).                                                                                                                                                                                                                                                                                                                                                  |
| `{"type":"no-log","session":"<id>","conversation":"<bridge>"}`                                                                              | The session is not that conversation, or no longer.                                                                                                                                                                                                                                                                                                                                                                                               |
| `{"type":"started","session":"<id>"}`                                                                                                       | The session a `start` made. It is in the `sessions` sent just before.                                                                                                                                                                                                                                                                                                                                                                             |
| `{"type":"written","file":"<id>","size":<bytes>,"changed":<ms>}`                                                                            | The file took every piece of a `write`, and is this size, written at this time (milliseconds since 1970).                                                                                                                                                                                                                                                                                                                                         |
| `{"type":"kept","file":"<id>","size":<bytes>,"changed":<ms>}`                                                                               | The file was not as a `write` said it `was`: it is left as it is, which is this.                                                                                                                                                                                                                                                                                                                                                                  |
| `{"type":"folder","folder":"<id>","name":"…","items":[…]}`                                                                                  | What a folder holds, in the drive's name order. `folder` is absent for the top of the drive.                                                                                                                                                                                                                                                                                                                                                      |
| `{"type":"no-folder","folder":"<id>"}`                                                                                                      | The folder a `list` named is not in the drive.                                                                                                                                                                                                                                                                                                                                                                                                    |
| `{"type":"bytes","file":"<id>","from":0,"size":1204,"data":"…"}`                                                                            | Bytes of a file from `from`, as base64, at most 1 MiB a message, and the whole file's `size`. A device asks again from where these end until it has `size` bytes.                                                                                                                                                                                                                                                                                 |
| `{"type":"no-file","file":"<id>"}`                                                                                                          | The file a `read` named is not in the drive or can't be read. `picture` is echoed when one was asked for.                                                                                                                                                                                                                                                                                                                                         |
| `{"type":"pages","file":"<id>","width":612,"height":792,"count":3}`                                                                         | The file is shown as `count` pages, each `width` × `height` points.                                                                                                                                                                                                                                                                                                                                                                               |
| `{"type":"marks","file":"<id>","page":0,"width":390,"marks":[…]}`                                                                           | What a page draws, back to front, laid out `width` points wide.                                                                                                                                                                                                                                                                                                                                                                                   |
| `{"type":"no-pages","file":"<id>"}`                                                                                                         | The file is not a kind shown as pages, or could not be read as one.                                                                                                                                                                                                                                                                                                                                                                               |
| `{"type":"table","file":"<id>","sheets":[…]}`                                                                                               | The file is shown as these sheets.                                                                                                                                                                                                                                                                                                                                                                                                                |
| `{"type":"rows","file":"<id>","sheet":0,"from":0,"rows":[…]}`                                                                               | Rows of a sheet from row `from`. What was asked for comes in as many of these as hold it, in order. A row larger than a message is cut, and its last cell is `…`.                                                                                                                                                                                                                                                                                 |
| `{"type":"no-table","file":"<id>"}`                                                                                                         | The file is not a kind shown as a table, or could not be read as one.                                                                                                                                                                                                                                                                                                                                                                             |
| `{"type":"cell","file":"<id>","sheet":0,"row":4,"column":1,"text":"46"}`                                                                    | What a cell is typed over: what it says, or for a workbook's number the number as the file holds it. With `"why":"…"` in place of `text` the cell takes no change.                                                                                                                                                                                                                                                                                |
| `{"type":"run","file":"<id>","run":"<run>","text":"…"}`                                                                                     | What a run says as it is typed over. `text` is absent when it takes no change.                                                                                                                                                                                                                                                                                                                                                                    |
| `{"type":"held","file":"<id>","text":"…","labelled":true}`                                                                                  | The text a file holds though it is not text; `text` is absent when it holds none. `labelled` text is lines of a label, a colon and a value (`Title: Blue Monday`), a fact of the file a line.                                                                                                                                                                                                                                                     |
| `{"type":"changed","file":"<id>"}`                                                                                                          | The file took the change asked for, and was written. Ask again for what is shown of it.                                                                                                                                                                                                                                                                                                                                                           |
| `{"type":"unchanged","file":"<id>","why":"value"}`                                                                                          | The file did not take the change, and is as it was. `why` is `value` (the file cannot hold that there, or says it already), `formula` (a formula that reads the cell cannot be worked out here), `formula-cell` (a formula works the cell out), `same-length` (the file keeps text the length it had), `no-room` (a title has only the room it had) or `too-large` (the file is too large to be changed here).                                    |
| `{"type":"live","file":"<id>","live":"<live>","entry":"nr://files/Apps.html","scripts":[…],"rules":{…},"schemes":[…],"web":{…},"told":"…"}` | The file runs as live page `live`: what its web view loads first and how it runs it (see Live pages).                                                                                                                                                                                                                                                                                                                                             |
| `{"type":"no-live","file":"<id>"}`                                                                                                          | The file is no HTML file of the drive, and runs as no live page.                                                                                                                                                                                                                                                                                                                                                                                  |
| `{"type":"fetched","live":"<live>","request":3,"status":200,"headers":{…},"from":0,"size":1204,"data":"…"}`                                 | A piece of the answer to a request: `status` and `headers` in the first piece only, then bytes of the body from `from`, as base64, at most 1 MiB a message, and the whole body's `size`.                                                                                                                                                                                                                                                          |
| `{"type":"live-changed","live":"<live>","reload":true}`                                                                                     | Something the live page read changed: with `reload` a file of its folder, so the page loads again; otherwise a database it asked, so the device runs the page's `told`.                                                                                                                                                                                                                                                                           |
| `{"type":"blocks","file":"<id>","revision":4,"title":"…","titled":true,"blocks":[…],"batch":4,"landing":{…},"undo":true,"redo":false}`      | The page as blocks at `revision` (see Typing in a page): absent when it is as it was at the revision the device has. `batch` and `landing` come after an `edit-blocks`.                                                                                                                                                                                                                                                                           |
| `{"type":"blocks-changed","file":"<id>"}`                                                                                                   | Someone else changed a page the device has open: it asks for the `blocks` again (see Typing in a page). Only from a computer whose `can` lists `blocks-changed`.                                                                                                                                                                                                                                                                                  |
| `{"type":"no-blocks","file":"<id>"}`                                                                                                        | The file is no page of the drive that may be typed in, or could not be read as one.                                                                                                                                                                                                                                                                                                                                                               |
| `{"type":"source","file":"<id>","size":1204,"changed":1766188800000}`                                                                       | The file is text with a view of its own, shown as its source on the device as on the computer; it is this size, written then, for the `was` of a `write`.                                                                                                                                                                                                                                                                                         |
| `{"type":"no-source","file":"<id>"}`                                                                                                        | The file has no source to show apart from its view: it is shown as its text anyway, or is not text.                                                                                                                                                                                                                                                                                                                                               |
| `{"type":"colours","file":"<id>","units":812,"light":{…},"dark":{…}}`                                                                       | The file's text in its colours, as it was `units` UTF-16 units long when it was read (see Code in its colours).                                                                                                                                                                                                                                                                                                                                   |
| `{"type":"chart","file":"<id>","sheet":0,"chart":1,"width":480,"height":288,"marks":[…]}`                                                   | What the chart draws laid out this size, back to front (see Charts).                                                                                                                                                                                                                                                                                                                                                                              |
| `{"type":"no-chart","file":"<id>","sheet":0,"chart":1}`                                                                                     | The sheet has no such chart.                                                                                                                                                                                                                                                                                                                                                                                                                      |
| `{"type":"diagram","token":"<token>","light":{"svg":"<svg…","width":265,"height":230},"dark":{…}}`                                          | The diagram drawn in both looks: its SVG, and the size it is drawn at in points (see Diagrams).                                                                                                                                                                                                                                                                                                                                                   |
| `{"type":"no-diagram","token":"<token>","why":"Diagram parse error…"}`                                                                      | The diagram cannot be drawn, and why, in one line.                                                                                                                                                                                                                                                                                                                                                                                                |
| `{"type":"model","file":"<id>","still":"<base64 PNG>"}`                                                                                     | The file is a 3D model and this is its still; with `"drawing":true` in place of `still` it is being drawn, so ask again; with neither it cannot be drawn.                                                                                                                                                                                                                                                                                         |
| `{"type":"no-model","file":"<id>"}`                                                                                                         | The file is no 3D model.                                                                                                                                                                                                                                                                                                                                                                                                                          |
| `{"type":"scene","file":"<id>","from":0,"size":1638692,"data":"…"}`                                                                         | Bytes of the model made ready to draw from `from`, as base64, at most 1 MiB a message, and the whole's `size`.                                                                                                                                                                                                                                                                                                                                    |
| `{"type":"no-scene","file":"<id>"}`                                                                                                         | The file is no 3D model, or cannot be drawn.                                                                                                                                                                                                                                                                                                                                                                                                      |
| `{"type":"art","name":"<name>","from":0,"size":555370,"data":"…"}`                                                                          | Bytes of a file of the theme from `from`, as base64, at most 1 MiB a message, and the whole's `size`.                                                                                                                                                                                                                                                                                                                                             |
| `{"type":"no-art","name":"<name>"}`                                                                                                         | The theme in use has no file so called: it changed, or the file did. The `look` that follows says what it has now.                                                                                                                                                                                                                                                                                                                                |
| `{"type":"no-colours","file":"<id>"}`                                                                                                       | The file is no text the computer colours: a kind with no grammar, too long, or not text.                                                                                                                                                                                                                                                                                                                                                          |

A session:

```json
{
  "id": "…",
  "name": "Build",
  "folder": "Work / App",
  "doing": "Fixing the tests",
  "agent": "Claude Code",
  "activity": "needs-you"
}
```

`activity` is `needs-you`, `finished`, `working` or `idle`. `agent` and `doing` may be empty. A session that asks the person something has `question`, its first 240 characters, the same words a notice of it carries, and `asks`, what kind of thing it asks: `permission` (leave for a tool), `question` (the agent's own), `notice` (that it waits) or `password` (a program in its terminal reads a line with the terminal's echo off, as `sudo`, `ssh` and `git` do to ask for one). A device tells them apart by `asks`, never by the words: a password is typed, so a device offers no Enter or Escape to answer it with (Enter would send an empty password, and Escape is a letter of one). A computer from before sends no `asks`.

An item in a folder:

```json
{ "id": "…", "name": "Notes", "kind": "page", "size": 1204, "extension": "md" }
```

`kind` is `folder`, `page`, `image`, `video`, `audio` or `file`. No file is a `terminal` any
longer: a session is not a file, and is listed with the sessions. `size` is in bytes and
absent for a folder. `name` is as the drive shows it: a page is without its `.md`. `extension` is absent for a folder or a bare name. An id lasts while the computer's Northroom runs; list again after
reconnecting.

## A conversation's log

What Northroom on a computer draws of a conversation it reads from one file: the log the app's
bridge keeps of it (`northroom_bridge::log`), JSON lines, which only grows. Another computer
keeps a copy of that file and draws the conversation from it as if its agent ran there. A phone
asks for `history` instead, which is far less to read and to draw.

- After `log`, the computer sends what the log holds from `from` on, then what is added to it as
  it is added, until `unfollow`, another `log` for the session, or the link's end. `data` is the
  bytes packed as raw deflate and written as base64: at most 256 KiB of them a message, cut
  anywhere, in the middle of a line too.
- It sends at most 1 MiB past what the device last said it has, with `log` or `log-taken`.
- A link that comes back follows on from the length of its copy, so nothing is sent twice. A
  `log` message whose `from` is 0 begins the copy again.
- To say something with a file of the device's own, it sends the file with `upload` and
  `"beside":true`, which keeps it beside the conversations and not in the drive (up to 64 MB).
  The `receipt` of its last piece has the file's path there as `value`; the ones before are not
  answered. The `say` order names that path.

## Pages

A PDF, a Word, PowerPoint, OpenDocument, RTF, Pages, Keynote or Numbers file, a Photoshop or
camera raw picture and a font are shown as pages. The computer reads the file and says what
each page draws, so a device reads none of these formats: it draws five kinds of mark, in points
from the page's top left, and scales them to its screen (a page `width` points wide is
`width × height ÷ width` of `pages` tall).

```json
{ "mark": "fill", "frame": [20, 40, 100, 60], "form": "rounded", "radius": 8, "colour": "#1f6b4aff" }
{ "mark": "outline", "frame": [20, 40, 100, 60], "form": "box", "colour": "#000000ff", "width": 1 }
{ "mark": "picture", "frame": [0, 0, 390, 220], "picture": 2, "crop": [0, 0, 0, 0] }
{ "mark": "words", "text": "Harbor Monthly", "x": 24, "top": 300, "height": 34, "size": 28,
  "weight": 700, "line_size": 28, "colour": "#111111ff" }
{ "mark": "figure", "path": "M0 0L10 0Q10 5 5 5Z", "colour": "#111111ff" }
```

- A `frame` is left, top, width and height. A colour is `#rrggbbaa`.
- `form` is `box`, `rounded` (with `radius`), `oval`, `line` (top left to bottom right) or
  `rising-line`.
- A `picture` is read with `read` and its `picture` number; its bytes are a PNG, JPEG or
  another picture format. `crop` is the share cut from its left, top, right and bottom before
  it fills the frame. A PDF page's drawing arrives as pictures.
- `words` is one line of text in one look, in a line box `height` tall at `top`. Its baseline
  is that of text `line_size` large centred in the box. `weight` is as CSS numbers it; `mono`
  and `slanted` are true when present. The computer measured the text in Inter (Geist Mono for
  `mono`), so a device that sets it in the same faces breaks no line differently.
- A `figure` is a filled path as SVG writes one (`M`, `L`, `Q`, `C`, `Z`), filled by the
  nonzero rule.

## Tables

Delimited text (`.csv`, `.tsv`), an Excel or OpenDocument workbook, a SQLite database, contacts
(`.vcf`), events (`.ics`) and an archive's listing are shown as a table: sheets of rows of
cells. The computer reads the file, so a device reads none of these formats.

Delimited text of over 1 MB is read a piece at a time (ADR-0031) and answered the same way. One
that takes longer than five seconds to count is listed with the rows counted by then; asked for
again, `table` says how many there are now. Its cells take no change (`too-large`).

A sheet, as `table` lists it:

```json
{ "name": "Plans", "columns": ["A", "B", "C"], "widths": [120, 96, 96], "rows": 4 }
```

`columns` are the headers: column letters, or a database table's column names. `widths` are in
points, as the computer shows the columns.

A row, as `rows` sends it, is its cells by column. An empty cell is `null`, and the empty cells
a row ends in are left out:

```json
[{ "text": "Weekday", "bold": true }, null, { "text": "$18", "align": "end" }]
```

`align` is `center` or `end`, absent for a cell at the start of its column. `bold` is true when
present.

A screen:

```json
{
  "columns": 48,
  "lines": 30,
  "ink": "#eeeef0",
  "ground": "#111111",
  "cursor": [3, 7],
  "rows": [
    [{ "column": 0, "text": "$ cargo test" }],
    [],
    [{ "column": 0, "text": "ok", "ink": "#116329", "bold": true }]
  ]
}
```

- `rows` has one entry a line, top to bottom. Each is runs of text in one look, starting at
  `column`; a wide character takes two columns. Blank ends of lines are left out.
- A run may have `ink` and `ground` (`#rrggbb`; the screen's own when absent) and `bold`,
  `italic`, `dim`, `underline` and `strikeout` (false when absent).
- The colours are the ones the computer's own window draws: text in one of the sixteen named
  colours on the terminal's own ground is moved by its lightness until it reads there at 4.5:1
  (ADR-0027), and a program's own pair, its 24-bit colours and the indexed ones past the
  sixteen are as it asked. Before 2026-12-19 a device was sent the sixteen as they are given.
- `cursor` is its line and column, absent when it is hidden or scrolled out of view.

## Charts

A computer whose `can` lists `charts` draws a workbook's charts for a device, over its cells
where the sheet places them, as it draws them for itself. A sheet `table` lists says where
each chart stands in `charts`:

```json
{ "from": [1, 2, 0.5, 0], "to": [8, 17, 1, 0.5] }
{ "from": [0, 20, 0, 0], "size": [480, 288] }
{ "at": [10, 20], "size": [480, 288] }
```

- A corner is a cell's column and row, then how far into the cell across and down, as shares
  of it, so a device places it in its own cells whatever their sizes. A chart stands between
  two corners, from one at a size of its own in points, or at points from the top-left of the
  sheet's first cell.
- `chart` asks for a chart laid out at the size it stands at on the device, its data on
  `grounds`, what the device draws the sheet on. The marks, in points from the chart's top-left:

  ```json
  { "mark": "fill", "frame": [0, 0, 480, 288], "ink": "ground" }
  { "mark": "dot", "frame": [40, 60, 6, 6], "light": "#257de0", "dark": "#338ced" }
  { "mark": "stroke", "points": [40, 60, 80, 52], "width": 2, "light": "#257de0", "dark": "#338ced" }
  { "mark": "shape", "points": [240, 144, 240, 40, 300, 60], "light": "#f47230", "dark": "#e76624" }
  { "mark": "words", "text": "Sales", "x": 210, "top": 12, "height": 20, "size": 14, "weight": 600, "ink": "text" }
  ```

  A mark is in one of the device's own colours (`ink`: `ground`, `rule`, `text` or `muted`), or
  in a data colour for each look. Words are one line in a box `height` tall at `top`, whose
  baseline is that of text `size` large centred in it, measured in Inter.

## Diagrams

A computer whose `can` lists `diagrams` draws Mermaid diagrams for a device, which reads no
Mermaid. The device asks by a diagram's `source`, wherever it read it: a closed code block that
names `mermaid` in what an agent said or in a page, or a `.mmd` file. It shows the source until
the drawing comes, when none does, and while the block's fence is still open.

- `light` and `dark` each say the `ground` the device draws the diagram on and the `ink` of its
  words, `#rrggbb`; the computer makes the other colours of the two. Both looks come in one answer.
- The drawing is laid out for a phone's width: boxes closer and words wrapped sooner than on the
  computer. A device draws it whole, no larger than its size, and larger when it is pressed.
- The SVG holds words an agent wrote. A device runs no script in it, loads nothing it names and
  follows no link in it.
- One of over 256 KB of source, or 1 MiB drawn, is answered with `no-diagram`.

## Models

A computer whose `can` lists `models` says which files are 3D models (`model`), with the still
it keeps for each, a PNG, or `"drawing": true` while it draws it, and sends a model ready for
the device to draw itself (`scene`, read a piece at a time as `read` reads a file). What a scene
holds: four bytes, the length of a JSON head, little-endian; the head; then the data the head
places, each run from a multiple of four bytes, by its offset and length after the head.

- `shader`: the model's shader in Metal's shading language, translated from the computer's
  own, with its `vertex` and `fragment` functions. It reads the frame's uniforms at buffer 0 and
  a material's at buffer 1, the studio and the DFG table at textures and samplers 0 and 1, and
  a part's five maps (base, metal and roughness, normal, occlusion, emission) at 2 to 6; the
  corners come in as the vertex stage's input from buffer 2, 18 floats each (position 3,
  normal 3, tangent 4, two sets of texture coordinates 2 each, colour 4).
- `framing`: the centre of the model's bounds, its scale, the centre of the cut square and half
  its side. `frame`: the frame's 84 uniforms at rest; a device writes the model's matrix
  (0–15), its turn (16–31) and the cut (48–51) for each look, and keeps the rest.
- `studio`: the studio's reflections, a level of half floats each (four a pixel), the first
  512 by 256; `dfg`: the DFG table, two half floats a cell.
- `textures`: each a PNG, whether it is read as sRGB, and how it is sampled (`wrap` along u
  and v, `repeat`, `clamp` or `mirror`; whether it is smooth up, down and between its smaller
  copies; whether it has them).
- `parts`: each its corners and its triangles (`u32` each, `count` of them), its material's 68
  uniforms, the texture of each map by its place in `textures` (-1 for none), whether it is
  see-through (drawn after the rest, farthest first, back faces then front) and the middle of
  its corners, by which it is ordered.

A device draws it in one pass of four samples a pixel on the studio's grey, as the computer's
renderer does (`model::draw`), and turns it as the computer's turntable does (`model::look`).

## Themes

`look` says how the computer looks, for each mode, so that a device looks the same (`remote::dress`).
A computer from 1.16.0 or before sends the five colours alone.

```json
{
  "accent": "#a52f1f",
  "dress": {
    "colors": { "foreground": "#201c17ff", "ground": "#f5eedeae", "panel": "#ece5d6ff" },
    "picture": {
      "picture": "56157e0a05ea28bd0a30262a13d114a7",
      "depth": "93042ae5ae572efc43091f3e8d4bb5d7",
      "worst": "#c9c2b3",
      "scene": [0, 0, 0, 0, 0, 0, 0, 1],
      "blur": { "level": 5.2, "shrinks": 8 }
    },
    "heading": "f4d83d34d1f6c741193e4acf4b3dff95"
  }
}
```

- `colors`: every colour of the theme by its name, `#rrggbbaa`, as a widget's page has it
  ([widgets.md](widgets.md)). Over a picture they are those for glass, and `ground` is the glass's
  tint, as thick as text on it needs.
- `picture`: the painting, its `depth` (a PNG, near is light) and, while the day passes into it, the
  same place by `night`. `worst` is the glass where the picture makes it worst for text, for a colour
  that is to be read on it. `scene` is the numbers the shader reads at buffer 0. The device writes the
  first eight: its size and the picture's in pixels, the pointer (the phone's tilt), the time in
  seconds and the scale; what the rest say is in `scene::sent`. `blur` is how the picture is blurred
  behind the glass: `shrinks` is how many times smaller than the window the device draws that copy,
  and it writes both over numbers 208 and 209 as it does. Without `blur` it is eight times smaller.
- `heading`: the face of headings, a font file.
- `mode`: `light` or `dark` when the person chose one on the computer or left it to the sun there, for
  the device to keep to. Without it the device follows its own.
- `moves`: whether the person lets themes move.
- `shader`: a JSON file of three shaders in Metal's shading language, translated from the
  computer's own (`source`), with the names of their functions: `cover` lays a triangle over the
  target, `frost` blurs the picture for the glass and `shade` draws the scene. They read the picture,
  the depth, the frosted copy and the night at textures 0 to 3 and one sampler at 0.

Every file is called by the first 32 digits of its SHA-256, so a device keeps it under that name, asks
for it once, whatever theme it comes in, and does not keep one that is not what its name says. A device
shows a theme once its files are here, and until then the one before it. A picture over 32 MB or in
vectors is not sent, and its theme comes as colours.

## Live pages

An HTML file runs as a live page on a computer: its scripts run, it reads the files of its own
folder and below, the libraries and fonts the computer keeps, and the SQLite databases of its
folder (`window.__nr.sql`), and no request of it leaves the machine. A computer whose `can`
lists `live` runs one the same way for a device, whose web view is then one more of its own:
it passes every request the page makes, and the computer answers it as it answers its own web
views. A page that shows other pages of its folder in frames, or keeps its data in a database,
works on the device as it does on the computer, and the device reads no file and holds no rule.

`live` says how the device's web view runs the page:

```json
{
  "type": "live",
  "file": "<id>",
  "live": "l1",
  "entry": "nr://files/Apps.html",
  "scripts": ["…", "…"],
  "rules": { "name": "northroom-no-network-1", "list": "[{\"trigger\":…}]" },
  "schemes": ["nr", "about", "data", "blob"],
  "web": { "video": true, "sound": false, "windows": false, "fullscreen": false, "airplay": false },
  "told": "window.dispatchEvent(new Event('nr:change')); undefined"
}
```

- `live` names the page. No name is given twice, on any link or after the computer restarts,
  so a device keys the page's web view by it, and the page of a link before is told it is gone.
- The web view keeps nothing between pages: no cookies, no storage.
- It runs `scripts` at the start of every frame, in order, then defines
  `window.__nrPost(message)`, which the scripts post the page's errors to.
- It compiles `rules` (WebKit's content rule format) and adds them before it loads anything,
  so every request to the network is refused. A device that can't compile them loads nothing.
  The compiled copy may be kept under `name`, which changes whenever the rules do.
- It navigates, in the page and in its frames, only to `schemes`, and downloads nothing.
- `web` says what may happen without the person: `video` and `sound` playing on their own, a
  script opening `windows`, an element taking the whole screen (`fullscreen`), and media sent
  to another device (`airplay`).
- It loads `entry`, and passes each request for the entry's scheme as a `fetch`. A body longer
  than one message comes a piece at a time: the device asks with `fetch-more` from where each
  piece ends until it has `size`. A page or request the computer no longer runs, after a
  `close-live` or a new link, is answered with status 410 and no body. A request on its way
  when the link ends is answered on no other link, so the device fails it then.
- The computer answers a page's requests apart from its other messages, several at once, each
  as soon as it is ready: a query that waits on its database holds up nothing else. So the
  `fetched` come in no set order, and a device matches each to its request by `request`.
- When `live-changed` comes with `reload` it loads the page again; without, it runs `told` in
  the page's top window, which tells every window of the page, each frame's at any depth too,
  that a database it asked changed: a page shown in a frame (a tab of a page that frames its
  others) asks again as the top does. Before 2026-12-19 `told` reached the top window alone.

The computer runs a device's live pages only while its link lasts, and at most 64 at once (eight
before 2026-12-29): one more closes the oldest. A device asks again with `live` after it connects
again. The device is not told which was closed, so Northroom's phone, which shows eight at most,
closes one of its own before it asks for a ninth: the widget of Home that came into sight longest
ago.

A page posts `{"type":"open","path":"…"}` when it asks to open a file (`window.__nr.open`). The device
opens it over the page, found with `resolve` from the page's folder, or from the top of the drive when
it starts with `/`, and only within five seconds of a press in the page, once for each press.

## Changing a file

A computer whose `can` lists `change` makes the changes its own views make, with the same
code, so a device changes a file without reading its format. Each change is written at once
and leaves every other part of the file as it was; a change the file cannot take that way is
answered with `unchanged` and the file is left alone. There is no message to take a change
back: a device sets what was there before.

- A cell of a table (`cell`, `set-cell`): delimited text, an Excel workbook (the formulas
  that read the cell are worked out again), an OpenDocument spreadsheet's text, a number of
  an Excel 97–2003 workbook, a database's value, a one-line field of a contact or an event,
  and the name of a file in a zip archive (its first column).
- A run of text on a page (`run`, `set-run`): a Word, PowerPoint, OpenDocument or rich text
  file. Words that can be typed over carry `"run":"<run>"` in `marks`; a run may be drawn as
  several `words`, one a line. An Office 97–2003 file takes only text of the same length.
- A field of a PDF's form (`set-field`). `marks` lists a page's fields beside its marks,
  placed as they are:

  ```json
  { "field": 0, "frame": [72, 140, 180, 18], "text": "Ada", "size": 11 }
  { "field": 1, "frame": [72, 170, 12, 12], "checked": false }
  ```

- The text a file holds though it is not text (`held`, `set-held`): what a sound, a font or
  a Matroska film says of itself, as labelled lines; a binary model's JSON, header or name;
  and the words of a Keynote, Pages or Numbers document, a line a paragraph. A device sends
  the whole text back with its change.
- A quarter turn of a picture or a film (`turn`), either way.
- Any other text file is read with `read` and written whole with `write`, with `was` so a
  newer version on the computer is not written over.
- A file that is text with a view of its own (an HTML page, an SVG, delimited text, a 3D model
  written as text, contacts and events) is shown as its source as the computer's View ▸ Show
  Source shows it: the computer says which files are (`source`, answered with the file's `size`
  and `changed` for the `was` of a `write`), and the device reads and writes the text as any
  text file's. A file shown as its text anyway, a page and a file that is not text are
  answered with `no-source`.

Northroom's phone takes back as many of the changes it made as the person asks, the last first,
and makes them again, each by setting what was there or what it made; a change the file no
longer takes, because it was changed since, is let go.

## Typing in a page

A computer whose `can` lists `blocks` reads a page (a Markdown file) into its blocks as its own
page view does, and a device types in the page where it is laid out: headings, paragraphs,
lists, to-dos, quotes, code and tables' cells. The device reads no Markdown and writes none:
it sends what the person did as steps, and the computer makes each step by its page editor's
own code, on the Markdown the words stand for, and writes the file.

A block, as `blocks` lists it:

```json
{
  "id": "a1b2c3d4",
  "kind": "todo",
  "indent": 1,
  "checked": false,
  "text": "Call Maya",
  "marks": [{ "from": 5, "to": 9, "bold": true }]
}
```

- `kind` is `paragraph`, `heading` (with `level`, 1 to 3), `bullet`, `numbered` (with
  `number`, the number it shows), `todo` (with `checked`), `quote`, `code` (with `language`
  when it names one), `html`, `divider`, `table`, `media` (with `caption`) or `player`. A list
  item has `indent`, how many levels in it is (0 to 4). A kind a device does not know is shown
  by its `text`, if any.
- `text` is the words as they show, the Markdown's marks left out; a `code` or `html` block's
  is its source as written. `marks` are runs over the words, `from` and `to` in UTF-16 units:
  `bold`, `italic`, `strike` and `code` are true when present, `link` is where a link leads
  (a device opens only web and mail addresses, as the computer does), and `image` marks the
  words a picture says it shows, in its place.
- A table has `rows` of cells, the first row its headings, each `{"text","marks"}`.
- `id` names the block in steps. It lasts while the computer keeps the page open for the
  device; the blocks of a change someone else made come with new ones.

A step, as `steps` lists them, in the order they were taken, each on the blocks as the step
before left them; offsets are UTF-16 units of the words as they show:

```json
{ "do": "type", "block": "a1b2c3d4", "from": 9, "to": 9, "text": " today" }
{ "do": "type", "block": "e5f6a7b8", "cell": [1, 0], "from": 0, "to": 3, "text": "Tea" }
{ "do": "split", "block": "a1b2c3d4", "from": 4, "to": 4, "new": "n7c1-1" }
{ "do": "join", "block": "a1b2c3d4" }
{ "do": "tick", "block": "a1b2c3d4" }
{ "do": "turn", "block": "a1b2c3d4", "into": "heading-2" }
{ "do": "indent", "block": "a1b2c3d4", "out": true }
{ "do": "title", "from": 0, "to": 4, "text": "Plans" }
{ "do": "undo" }
{ "do": "redo" }
```

- `type` types `text` over `from..to` of a block's words, or of a table's cell. Typed letters
  go in after the letter before them, inside its marks, as a text view gives typing the look
  of the letter before the caret; at the very start, inside the first letter's. What is typed
  is Markdown: `**word**` typed by hand becomes bold once it closes, and `# `, `- `, `1. `,
  `[] `, `> ` or a fence typed at a line's start turns the line, as on the computer.
- `split` is Return with `from..to` chosen. The block it makes is named `new`, a name the
  device chose that is no computer's id (a computer's ids are eight hex digits), so later steps
  can name it before the computer answers. A list goes on as a list; an empty list item leaves
  the list instead; Return at the very start of a line opens a line above it, which is then
  the one named `new`.
- `join` is Backspace at a block's start: a list item first comes out a level, then out of the
  list, a heading or quote becomes plain words, and plain words join the block above.
- `turn` makes the block `paragraph`, `heading-1` to `heading-3`, `bullet`, `numbered`, `todo`,
  `quote`, `code`, `divider` or `table`, as the computer's `/` menu does; `indent` is Tab, or
  Shift-Tab with `out`; `title` types over the page's title where `titled` says the file
  states one.
- `undo` takes back the last batch that changed the page, and `redo` makes it again. Each is
  alone in its batch. A change someone else made to the file forgets every step before it, as
  on the computer.
- A step naming an unknown block refuses the batch. A step a known block cannot take does nothing.

The computer applies a batch to the blocks the phone saw, then merges changes from disk
block by block (`page::merge`). When both writers changed the same paragraph, it keeps both
versions. The computer confirms each batch in order after saving it. An already saved batch
can be sent again without repeating its steps. The answer carries `landing`, where the step
left the caret. If the computer cannot save a batch it answers `no-blocks`. The phone keeps
unconfirmed edits in memory even after the page closes. It sends one batch at a time and
retries an unanswered batch on reconnect. Only a lookup can open a page on the computer, so
a replay after a restart cannot insert text into the title twice.

A device shows each step at once and sends them a batch at a time: Northroom's phone sends
typing a second after it pauses, as the computer saves, and Return, Backspace at a line's
start, a tick, a turn and an undo at once. It takes the computer's blocks in place of its own
whenever nothing it typed is still on its way, so a step it showed a little differently shows
as the computer made it a moment later.

A computer whose `can` lists `blocks-changed` says so within about 150 ms when someone else
changes a page a device has open, once for each change. It does not send the blocks: the device
asks for them with its `revision` once nothing typed there is on its way, and the answer to a
batch brings them too. So the steps being typed still name blocks the computer has. One from
before is asked every two seconds, and sends the blocks only when the page changed.

The computer keeps up to eight pages open for each device, by the device's key, so a link that
ends and comes back finds them; one more lets the one used longest ago go. A computer from
before sends no `blocks` in `can`, and a device reads the page with `read` and writes it with
`write`, as it did.

## Code in its colours

A computer whose `can` lists `colours` colours code for a device as it colours its own views:
a source file the device shows as its text (`colours`), each code block of a page (`blocks`)
and each code block of what an agent said (`history`). A device says the grounds it draws code
on in its light and dark looks, `#rrggbb`, and the computer moves each colour by its lightness
until it reads there at 4.5:1, as it does for its own grounds; both looks come in one answer.
A device holds no grammar: the computer's languages and themes are its own.

```json
{
  "light": {
    "inks": ["#cf222e", "#1f2328"],
    "runs": [
      [2, 0, 1],
      [7, 1]
    ]
  },
  "dark": {
    "inks": ["#ff7b72", "#e6edf3"],
    "runs": [
      [2, 0, 1],
      [7, 1]
    ]
  }
}
```

- Each look's `runs` cover the whole text end to end, each `[length, ink]` or
  `[length, ink, style]`: its length in UTF-16 units of the text as the device holds it (a line
  break of `\r\n` is two), its colour by its place in `inks`, and its style, bold (1),
  underlined (2) and struck through (4) added together. The computer draws code in no slant.
- `colours` answers a file with the runs and `units`, how long its text was when read: a device
  whose copy is another length lets them go. A device that typed since keeps each run's colour
  on either side of what it typed, and asks again once the file is written.
- `blocks` with `grounds` gives each `code` block whose fence names a language the computer
  colours `"colours"`, the same object, over its `text`.
- `history` with `grounds` gives a `said` part `code`: each of its code blocks the computer
  colours, by the block's `text`, with the runs beside it.

  ```json
  { "part": "said", "text": "…", "code": [{ "text": "fn a() {}", "light": {…}, "dark": {…} }] }
  ```

## What was said in a session

A terminal fitted to a phone is hard to read. Where a session's agent keeps a history of its
conversation, the computer reads it and a device can show what was said in the terminal's
place: what the person asked, what the agent answered, and what it did between.

```json
{ "part": "you", "text": "Sort the new transactions" }
{ "part": "you", "text": "Why is this cut off?\n\nShot.png", "words": "Why is this cut off?", "pictures": [{ "file": "/Users/ada/…/ab12.png", "name": "Shot.png", "width": 1179, "height": 2556 }] }
{ "part": "did", "steps": ["Read money.db", "Sync the bank"] }
{ "part": "said", "text": "Sorted 41 new transactions.\n\n| Date | Payee |\n|---|---|\n…" }
{ "part": "agents", "agents": [{ "id": "a8e3…", "title": "Read the bank's export", "about": "general-purpose", "state": "working", "steps": 4, "last": "Read the new rows", "files": 0, "stops": true, "began": 1766073600000 }] }
```

- `you` is what the person typed. When they sent pictures with it, `pictures` lists the ones the
  computer can read, each by the path to `read` it by, what its file was called and its size in
  pixels as shown, and `words` is what they typed without those names, which `text` has at its end
  for a device that shows words alone. `said` is what the agent answered, as it wrote it: Markdown.
  `did` is what the agent did between its words, a step a line, each at most 160 characters:
  what the agent said the step was for when it said, else the tool and the file, command or
  search it was used on. `agents` is the agents the agent started together, where it started
  them, a row each as it stands now: its title and kind, `state` (`working`, `needs-you`,
  `finished`, `stopped`, `failed` or `unknown`), how many steps it took and the last (in the
  words its agent gave for what the step is for, when it gave some), how many files it changed,
  whether it can be stopped on its own, and `began` and `ended`, when it last began to work and
  ended since, in milliseconds since 1970, each left out when not known (ADR-0023, ADR-0026). A
  device skips a part of a kind it does not know.
- An agent's own log is not kept, and no part holds it (ADR-0026).
- Parts are numbered from 0 in the order they happened. `from` is the number of the first part
  sent and `total` how many there are now. An answer holds at most 100 parts and about 1 MiB of
  them: asked for from a part on, the later ones wait; else the earlier ones do.
- The newest part may still grow: steps are added to a `did` while the agent works, and an
  `agents` part changes as its agents do, wherever it is. A device
  that has parts asks again with `from` set to its last part's number, and takes what comes in
  place of that part and after it.
- `conversation` names the conversation the parts are of, as its agent does. When a session
  starts another conversation the numbers begin again at 0, and a device that sees the name
  change lets go of the parts it has. A bridged session keeps one log across `/clear` and
  `/resume`, so its name gains `#` and a count each time the person leaves the conversation
  for another; such a conversation is answered with `history` even before anything is said
  in it, with no parts.
- A computer whose `can` lists `hear` says when the history a device has on its screen grows, within
  about 150 ms. While more than 64 KiB is still on its way to the device it holds back, then says all
  of it in one. Of one that does not, a device asks again while the session is `working`, and when its
  `activity` changes.
- A terminal program receives `type` and `press`. For a bridged agent, prefer `message`.
  Escape and interrupt stop the current turn. Other keys, including Return, grant no permissions.
  Use `decide` to answer a specific request.

`no-history` is the answer for a shell, for an agent whose history the computer has no reader
for, and for a session in which nothing has been said yet. Northroom reads Claude Code's
history. When that can't be read but Claude Code reported what it said as its last turn
ended, the answer is that alone: one `said` part, the first 1,200 characters of it, with an
empty `conversation`.

A history is the agent's own file, in a form its maker does not document and may change. The
computer only reads it, passes over what it can't read, and answers `no-history` when it
reads as nothing, so a device falls back to the terminal.

### A call

An agent whose maker gives it a voice that other programs can use can be called (ADR-0035). Today that
is Codex, for a person signed in with ChatGPT.

- The first `history` that answers a `hear` has a `voice`, and later ones have it when it changed:
  `{"offers":true}` when the agent can be called, and once it was called,
  `{"offers":true,"call":{"id":"<token>","answer":"<sdp>"}}`. A `voice` that is absent is as it was.
- The device makes a WebRTC offer with one audio track and a data channel named `oai-events`, sends it
  in a `call`, and takes the `answer` as the other end's. The sound then goes between the device and
  the agent's maker, not over this link, and goes on while the device is not connected here.
- A call that is over has `over` in place of the wait: why, or an empty string when it just ended. One
  the computer never answers is given up by the device (the app waits 25 seconds) with a `hang-up`.
- A session has one call at a time. Another `call` ends the one before it.
- What is said aloud is in the conversation's parts, as `you` and `said`, a few words more at a time
  as they are said. The two may speak at once, so a device that hears the conversation is told again
  from the first part that is still being said, which may not be the last it has.

## Following a session from another computer

A phone draws the screen it is sent (`watch`). A computer has a terminal of its own, so it
follows the session instead: it is sent the bytes the session's own terminal reads, and feeds
them to its terminal, which then scrolls, selects and resizes as for a session of its own.

- After `follow`, the first `output` messages bring a terminal that was just cleared to the
  session's state now: a reset, the screen with its colours, the cursor, and the modes the program
  set. The grid must be the one asked for. Every `output` after is what the session wrote next, in
  order, with nothing lost or repeated between the two.
- The state is given again in the middle of the output. It comes with the scrollback, once nothing
  waited to be sent and nothing was typed for a second, or for longer after one that had to be taken
  back. It comes as the screen alone when the session wrote faster than the link carries (Limits).
  The device does nothing for it, since the bytes say it all: they end an update of the screen that
  was cut off (`CSI ? 2026 l`), then hold the terminal as it is until the state is whole
  (`CSI ? 2026 h` to `l`).
- `output` is `{"type":"output","session":"<id>","data":"<base64>"}`, at most 8 KiB of
  output a message. A sequence may be cut between two messages.
- The terminal that follows answers none of the program's questions (colours, size, device
  kind): the session's own terminal does.
- A program on the alternate screen is sent as that screen alone; what its shell showed before
  it comes back when the program leaves.
- A followed session that ends or is not running is told as `gone`.
- After a link drops, connect, `hello`, and `follow` again: the state is sent afresh.

Northroom itself does this between two computers. Connect Device…, in the menu at the right of the
title bar, shows the code;
a press on the code copies the pairing link, and pasting it into the same dialog on the other
computer pairs that computer as a device of this one. Its window then has a switcher, which shows
this computer's drive in place of its own (below), and a session opens there as it does here.

## A computer's drive on another

Northroom on another computer shows this one's drive as this one's window does: its tree, tabs,
Home and sessions (ADR-0032). These messages are for a computer whose `can` lists `folders`. A
file or folder is named by its path from the root (`/`), here and in the `file` of a `read` or a
`write`, and a `stamp` is its `size` in bytes and when it was `changed`, in milliseconds since 1970. Northroom's phone lists a folder at a time by its id (`list`), and uses one of these: it sends
`folders` naming the drive itself, to be told how Home is laid out (`drive-look`) and what is at the
drive's top (`listing`), at once and each time that changes, and with it the folder of each widget
or tab whose file was not there, to show the file once it is. It runs the pages pinned to Home as live
pages, each by its path, and reads and writes the file of its tabs there, `.phone-tabs.json`
([Widgets](widgets.md), _On your phone_).

What the device asks:

- `{"type":"folders","folders":["","/Users/ada/Work/Films"]}`: these folders are in view, in place
  of those named before; the empty name is the drive itself. Each is answered with a `listing`, and
  again whenever what it holds changes, for as long as it is in view.
- `{"type":"find","path":"…"}`: is there anything at this path? Answered with `found` or
  `not-found`.
- `{"type":"arrange","token":"…","change":"move","path":"…","to":"…"}`: change the drive. `change`
  is `make-folder` (`path`), `move` (`path`, `to`), `copy` (`path`, `to`, which gets a number when
  it is taken), `compress` (`paths`; the archive is listed once it is whole), `trash` (`path`, into
  that computer's trash) or `restore` (`path`, `to`: puts back what a `trash` last took from
  `path`). Answered with a `receipt` whose `value` is why not when it was not made. The same
  `token` again is answered and changes nothing twice, so a device that lost its link asks again.
  A `trash` with `was`, a file's stamp, is refused when the file was written since.
- `write` with `"new":true` on its last piece makes a file: one that is there by now is left as it
  is and the answer is `kept`.
- `{"type":"search","words":"plan","hidden":false}`: the files and folders that match best by name.
  The drive is walked from the first `search` until `{"type":"search-over"}`. Answered with
  `matches`, and again as the walk finds more.
- `{"type":"drive-look","token":"…","widgets":{…},"icons":{…}}`: the drive is to look so, all of it:
  how Home is laid out and the icons chosen for files. Answered with `drive-look`, then a `receipt`.
- `{"type":"tabs","token":"…","was":[…],"now":[…]}`: the drive's tabs were `was` when both computers
  last had the same and are `now` on the asking one. The computer does to its own tabs what makes one
  the other, so what was done there meanwhile stays. Answered with `tabs`, then a `receipt`. Only for
  a computer whose `can` lists `tabs`.
- `{"type":"alike","about":"look",…}`: how the person's Northroom looks on the asking computer
  (_Both computers look alike_, below).
- `{"type":"starts-with","agent":"claude-acp","option":"model","value":"…"}`: that agent's next
  conversation starts with this option so. Answered with `starts`.
- `{"type":"checks","session":"<id>"}`: how is the work in that session's folder checked? Answered
  with `checks`.
- `{"type":"seen","session":"<id>"}`: the person has the session before them, so one that finished
  waits for them no longer.
- `start` may name its `folder` by its path, the `command` the session runs, and a `token`: said
  again it starts no second session, and one that could not start is answered with a `receipt`.

What the computer sends:

- `{"type":"listing","folder":"…","at":"<path>","data":"…"}`: all that is in the folder: a JSON list
  of `{"name","folder","size","changed"}`, deflated, as base64. A long one comes in several messages,
  each with the next part of `data` and all but the last with `"more":true`.
  `{"type":"no-listing","folder":"…"}` when it is not there.
- `{"type":"listed","arranged":3}`: the listings sent so far were made after that many of this
  link's changes (`arrange`, and a `write`'s last piece), so a device tells what it has just made
  from what is gone there.
- `{"type":"found","path":"…","folder":false,"size":1204,"changed":…}`, `{"type":"not-found","path":"…"}`.
- `{"type":"matches","words":"plan","matches":[{"path":"Films/Plan.md","kind":"file","size":…,"changed":…}]}`:
  best first, each `path` from the drive down.
- `{"type":"drive-look",…}` after `folders` and whenever how the drive looks changes there.
- `{"type":"tabs","tabs":[{"file":"<path>","opened":1767225600000,"waits":true},{"session":"<id>",…}]}`
  after `folders` and whenever the drive's tabs change: all of them, in their order (ADR-0039).
  `opened` is when a tab was last opened by that computer's clock, and `waits` says that an agent
  opened it and the person has not been to it on any computer. A tab that shows neither a `file` nor
  a `session` is of a later version and is passed over.
- `{"type":"starts","commands":["claude"],"converses":["claude"],"next":{…}}` after `folders` and
  whenever it changes: what a new session can start with, which of those are conversations, and
  what each agent's next one opens with.
- `{"type":"opened","path":"…","size":…,"changed":…}`: a program or an agent there opened this file.
  For a device that does not know `tabs`.
- `{"type":"checks","session":"<id>","tests":"bun test","bench":null}`.
- `started` has the `token` of the `start` it answers. `welcome` has `home`, the person's own folder,
  and a session's row has `works_in`, the folders its programs work in, so that a file its text
  names can be found.

A page of that drive is shown on the asking computer from the files that came, and asks its
databases of the computer they are on: a copy of a database lacks what a program that has it open
wrote last, and a page's write would replace the whole file. The device asks for the page with
`live`, by its path, and passes on only what the page asks of `__nr/sql`, with `fetch`. A
`live-changed` tells the page to ask again, and so does a link that came back. Northroom sends a
question once: one whose answer a lost link kept may have written something. A page that has no
answer after 15 seconds is told that a change of its may be saved there, and asks again once the
answer comes.

### Both computers look alike

Two of a person's computers show the look the person changed last, on whichever that was. `alike` is
an ask and a tell alike, and either side sends it: once they are linked, and again when the look
changes there.

- `{"type":"alike","about":"look","changed":1766500000000,"appearance":{…},"theme":{…}}`: how it
  looks there since `changed`, in milliseconds since 1970: the `appearance` of the settings file.
  The other computer puts it on when that is later than its own. `theme` is there for a theme that
  is a folder of the person's: the `key` its changes are kept under, the folder's `name`, what tells
  its `content` from any other's, whether it was `received` from someone else, and what it was made of as it `came` from them, which tells
  whether it was changed by hand since.
- `{"type":"alike","about":"wants","key":"…","at":{"file":0,"from":0}}`: that theme is not here as
  it is there, so send what it holds from this byte of this one of its files, in the order of their
  names.
- `{"type":"alike","about":"part","key":"…","at":{…},"file":"art/sea.png","data":"…","next":{…}}`:
  those bytes, at most 512 KiB, as base64, and where the theme goes on. The one without `next` ends
  it, and the look is put on once the theme is what its `content` says.

## Through SSH

A computer the person signs in to with SSH is reached with no pairing and no relay, and with
no window open there (ADR-0019). The messages are the ones above, framed the same way; only
what carries them differs.

- The computer listens at a Unix socket in the app's folder, `host.sock`, which only the
  person can open (mode 600). Whoever connects there already runs as that person, so a link
  through it is let in as a paired device is: `pair` is not needed, and no key names it.
- `northroom-host connect` joins its input and output to that socket, byte for byte. It starts
  Northroom with no window (`northroom-host serve`) first when nothing listens. So a link is
  `ssh <machine> northroom-host connect`: frames go to its input and come from its output.
  SSH signs in, encrypts and proves which computer it is.
- The app listens at the same socket while its window is open, so a computer is reached the
  same way whether the app or the host with no window serves its sessions. One of them serves
  at a time (`serving.lock` in the app's folder); the app takes the host's place when it
  starts, and the sessions pass between them under their keepers (ADR-0017).
- `northroom-host connect --wants <version>` ends with status 126 and a line that starts
  `northroom-host here is older than` when it is a copy another computer installed and is
  older than `<version>`. The line a computer runs to find the host ends with status 127 and
  `northroom-host is not installed here` when there is none. Either way the computer that
  connects copies a host there (its own for the same system and processor, else the one kept for that system in the app's folder under `hosts/`) into
  `~/.local/share/northroom/host/`, with the keeper beside it and the libraries and fonts its
  live pages read in `Resources/SceneHost`, and connects again. A computer that can't unpack
  them (it has no `tar`) gets the host without them, and its live pages go without.
- Northroom itself does this from Northroom > Connect Over SSH…, which takes what `ssh` takes:
  `user@host`, a Host from the SSH config, `user@host:2222` or `ssh://user@host:2222`. It
  runs `ssh` with `BatchMode=yes`, so a sign-in that needs a password or a code typed fails,
  and what `ssh` said is shown under the machine's name.

## Conversations and phone files

Use each message only when its name appears in the computer's `welcome.can`. Each gets a
`{"type":"receipt","token":"…","ok":true,"value":"…"}`. Use a fresh token for each request
except `decide` and `answer`, which echo the offer's token. Failure returns `ok:false` without
a value. A successful message or decision confirms dispatch. The agent can still fail or
decline it.

- `{"type":"compose","token":"…","program":"claude","folder":"…"}` starts a bridged session.
  Omit the folder id for the drive root. The host advertises this when the bridge is available.
  Programs are `claude`, `codex`, `agy`, `opencode`, `gemini`, `grok` and `copilot`. The receipt gives the
  session id after a sessions update. Wait for its nonempty `bridge` before sending text.
- `{"type":"message","token":"…","session":"…","bridge":"…","text":"…","files":[]}`
  delivers up to 65,536 bytes of text and eight drive file ids to that conversation. If the
  conversation changes, check the new session before sending again. Success returns an empty string.
- A session can carry `review` with `token`, `title`, `detail` and `allow`. Show the operation
  and send `{"type":"decide","session":"…","token":"…","allow":true}` for a single grant
  only if offered. It is not offered when the details are cut short, or when an agent the
  conversation's agent started asks, since its steps are not kept. Use false to reject. The
  computer checks the current request again.
  The receipt has no value. A device cannot grant permanent access with this message. A
  computer that takes `answer` still sends `review` beside `asked`, for a device from before.
- A session whose agent asks the person something carries `asked`, with every way to answer it
  that the computer's own list over the message box offers (ADR-0020), and is answered with
  `answer`, which the computer turns into what a press there gives, so the agent is answered as
  if the person had pressed it on the computer:

  ```json
  { "token": "9f…", "title": "Delete old receipts", "detail": "…the command, as Markdown…",
    "choices": [{ "name": "Allow" }, { "name": "Always allow" }, { "name": "Deny" }] }
  { "token": "4c…", "title": "Please answer the following questions.",
    "questions": [
      { "text": "Which colour?", "words": "words",
        "picks": [{ "name": "Blue", "about": "Calm" }, { "name": "Ochre", "about": "Warm" }] },
      { "text": "Which rooms?", "words": "words", "many": true,
        "picks": [{ "name": "Hall" }, { "name": "Kitchen" }, { "name": "Study" }] } ] }
  ```

  `choices` answer a request for leave, listed as the computer lists them: leave for this once
  first, wherever the agent puts it, after a choice that gives none (`Cancel`) when the agent
  gives no such leave, so a lasting leave is never the first. The first is the one the computer
  lights; a device should make it the plainest. `detail` is what the step would do, to be read
  before a choice is offered. Where it is cut short, or an agent the conversation's agent
  started asks (its steps are not kept), `detail` says to review the request on the computer
  and `Cancel` is the only choice. Send
  `{"type":"answer","session":"…","token":"…","choice":1}`, the choice's place from 0.

  `questions` are answered together, an answer to each in their order. A question offers
  `picks`, one of which answers it, or any number where `many` is true, and takes the person's
  own words where `words` says what they must be: `words`, a `number` or a `whole` number.
  Send `{"type":"answer","session":"…","token":"…","answers":[{"picks":[1]},{"picks":[0,2],"words":"Attic"}]}`:
  each answer's `picks` by their places from 0, and its `words`. A question that takes one
  answer takes one pick or words, not both; one that offers no picks may be passed over with
  neither (`{}`). An answer the computer's list could not give, an answer to another offer, or
  both `choice` and `answers` is refused, with `ok:false`, and the agent is told nothing.

  An agent the person has to sign in to is asked about the same way: one question whose `picks`
  are the ways it has of signing in, all of them. Where to do it then comes in the conversation,
  as a link in what the agent says, with any code to type there. A code the agent wants back is
  asked for as a question that takes `words`. When a browser on the computer is the only place,
  the conversation says so.

- `{"type":"upload","token":"…","name":"notes.md","from":0,"data":"…","last":true}`
  sends base64 data in order from byte zero. Send one file per connection at a time, up to
  1 MiB per piece before encoding and 20 MiB in all. Intermediate receipts return an empty
  string. The last piece creates a new file at the drive root and returns its id. Use a single
  visible filename. Uploading and sending to the agent are separate operations.
- `{"type":"resolve","token":"…","session":"…","path":"…"}` checks a file mentioned in a
  reply, optionally using the session folder. The returned path is relative to the drive.
  Use the normal folder listing and file readers to open it.

## Notices

A phone whose app is not running can't be reached over the link: only its maker can wake it. So
a device may ask for notices, and the computer sends them through a relay that passes them to
the maker. Northroom's phone app uses Apple's service and the relay at `push.northroom.com`
(`apps/push`), which holds the key Apple gave the app.

- The device makes a key of 32 random bytes and sends `notify` with it and the address its
  maker gave it (for a phone, Apple's device token as hex; `sandbox` says the token is one of
  Apple's test service). The computer keeps both with the paired device.
- When a session comes to need the person, or finishes with nobody watching, and still does
  four seconds later, the computer sends a notice to each paired device that asked and has no
  link open. A device with a link open shows the sessions itself; one that closed its link
  within thirty seconds of the session coming to wait is told all the same. A session back at
  the same question within a minute of its notice is not told of again.
- Tapping a notice opens the session. The phone refreshes its state and uses the current
  offer's token to answer. A notice alone cannot identify a permission request, so it offers no
  answer of its own: what is asked, a password included, is answered in the session.
- What the notice says is JSON, sealed with the device's key (ChaCha20-Poly1305: twelve random
  bytes, what they seal, the tag), then base64:
  `{"session":"<id>","name":"…","doing":"…","question":"…","activity":"needs-you"}`, `activity`
  being `needs-you` or `finished`. The device unseals it and puts it into words itself, and
  decides how loud it is: silent, a vibration or a sound, as the person chose in its Settings.
- The computer posts `{"token":"…","sandbox":false,"sealed":"<base64>","collapse":"<32 hex>"}`
  to the relay. `collapse` is the same for every notice of one session to one device, so a
  later one replaces an earlier one where they are shown; it is a hash and says nothing of the
  session. The relay and the maker learn which device is told and when, never what.
- A relay answer of 410 means the address is dead, and the computer forgets it.
- A device that is forgotten, or that sends `notify` with no token, is sent none.

### Notices from programs

A program of the person's may send the phone notices of its own: a trade that filled, a server
that went quiet. It says how loud each is to be, and may run away from the computer, so it can
tell of the computer itself going quiet.

- It posts to the same relay, to the `token` and `sandbox` the computer keeps for the device
  (`phone-link.json`, `notify`). They change when the app is installed or paired again.
- What it says is JSON:
  `{"id":"…","level":"important","title":"…","body":"…","link":"https://…"}`. `id` is the same
  for the same event, `body` may be empty, and `link`, a page on the web that a tap opens, may be
  left out.
- It is sealed with a key made from the device's: HKDF-SHA256 of that key, with no salt and
  `northroom program notice` as its info, 32 bytes. The cipher is AES-256-GCM, which every
  platform's own library has: twelve random bytes, what they seal, the tag, then base64. Whoever
  holds this key can send as a program, and can neither read a session's notice nor send one.

| `level`     | On the phone                                                                     |
| ----------- | -------------------------------------------------------------------------------- |
| `alarm`     | Rings like the Clock's alarm, through silent mode and Focus, until it is stopped |
| `important` | Shown at once with a sound, through Focus. Silent mode still mutes it            |
| `quiet`     | Put in the list, with no sound and the screen left dark                          |

- An alarm needs iOS 26 and the person's leave, which the app asks for once, when it is opened
  after a program's first notice. Without either it is as loud as an important one. The
  notification extension sets it (AlarmKit), so the app need not be running. Apple's documents
  don't say an extension may: a check rings one (`ProgramNoticeTests`).
- They are shown while the app is on screen too, and stay in the list until the person clears
  them: the inbox has only what sessions say.
- A sender may give the relay the `level` beside `sealed`. The relay and Apple then learn how
  loud a notice is, and one the phone can't open yet, as after a restart before it is unlocked,
  is still that loud, though it can't ring.
- `apps/ios/scripts/program-notice.ts` sends one.

## Limits

- A followed session that writes faster than the link carries is shown as it is, not all it
  wrote. Down a lane of its own, output that has waited 60 ms to leave is not sent once the session
  wrote over 64 KiB, nor while more than that goes before what was just typed; without one, output
  is held back once about 1 MiB waits. Then the device gets the state again, as after `follow`.
  What was left out is in it as far as the session's own scrollback has it.
- One session is watched at a time per device. Two devices watching one session share the grid
  of whichever asked last.
- The whole screen is sent on each change, at most about seven times a second, and for 200 ms after
  the device typed at most every 15 ms, so what was typed shows at once.
- Scrolling moves the terminal's one view: the computer's window scrolls with the device, and
  typing shows the newest output again. A full-screen program gets the scroll as its own wheel
  or arrow keys.
- A folder asked for by its id (`list`) is listed once; the computer does not say when it changes.
  One in view by its path (`folders`) is listed again each time it does.
- What a tool answered is not in a session's history, a picture it gave among it. A picture the
  person sent is there only in a session Northroom's bridge runs. An agent started by another
  agent is not in it.
- Claude Code's history is looked for under `~/.claude`; one kept elsewhere
  (`CLAUDE_CONFIG_DIR`) is not found, and its session shows as a terminal.
- A file is read whole, a piece at a time; there is no reading of part of a film as it plays.
- A 3D model is made ready to draw on the link's own thread: a large one holds the link's
  other answers for as long as it takes. One past 256 MB shows its still alone, and a texture
  is sent at most 2,048 pixels a side.
- One answer colours at most 64K UTF-16 units of code blocks (a page's, or the parts sent
  together); the blocks past them are plain. Colours made for grounds a device no longer draws
  on stay until it asks again.
- A restart on the computer can invalidate block ids while edits are on the way. The phone
  keeps those edits available to copy until the app quits or the computer is forgotten.
- A live page's web view on a phone can't switch WebRTC off as the computer's can, so the
  computer's first script takes its constructors from every window of the page before the
  page can reach it. Code the page runs inside the very call that makes a frame with an
  address, a script or a custom element put in with it, still finds that frame's first window
  with them: a page written to do so could reach the network.
