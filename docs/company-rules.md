# Rules a company sets

A company can make sure that Northroom on its computers links with no other device: no phone, no
other computer, no SSH. It puts one file on each computer, in a folder that only an administrator
can write to. The person who works there can't change it or get round it in Northroom.

## The file

`rules.json`:

```json
{ "other_devices": false }
```

| System  | Where                                               |
| ------- | --------------------------------------------------- |
| Windows | `C:\Program Files\Northroom\rules.json`             |
| macOS   | `/Library/Application Support/Northroom/rules.json` |
| Linux   | `/etc/northroom/rules.json`                         |

The folder is not there until you make it. Any tool that can put a file on a computer will do. On
macOS and Linux, make the folder and the file as root, readable by everyone and writable by nobody
else.

Northroom hears of the file while it runs. Links that are open end within a second or so, and
nothing has to be restarted. Take the file away, or say `true`, and the devices paired before come
back within a minute or so: they are kept, and not let in meanwhile.

## What it turns off

- A phone or another computer that connects to this one, on the same network or through a relay.
- Opening another computer from this one, by pairing or over SSH, and being opened over SSH through
  `northroom-host connect`.
- Stay Reachable When Closed, which keeps a computer reachable while Northroom is closed.
- Notices to phones about sessions that wait or have finished.

Connect Device… stays in the menu and says "Turned off by your company". The other two items go.

## See that it works

1. Put the file in place.
2. In Northroom, choose Connect Device… It must say "Turned off by your company".

Do this once for each way you roll it out. A key that Northroom does not know is passed over, so
that a rule for a later version does no harm in this one: `other_device` or `Other_Devices` turns
nothing off. A file that can't be read, or is not JSON, or says something other than `true` or
`false`, does turn links off, and Connect Device… says what is wrong with it.

## What it does not do

- **It binds only a Northroom that reads it.** Versions up to 1.27.0 do not. The source is public,
  so anyone who may run any program can also run one built without this, or try to keep this one
  from finding the file. To rule that out, control which programs may run.
- **An administrator can take it away.** Someone with administrator rights on their own computer can
  delete the file.
- **It covers Northroom alone.** It stops no other remote control, no file sharing and nothing an AI
  agent does by itself. Agents such as Claude Code have settings of their own for companies. It does
  not turn SSH off either: whoever may sign in to the computer that way can still run programs
  there.
- **It takes nothing back.** Files opened from another computer before stay on this one.
- **The other device is not told why.** It sees a computer that is out of reach.
