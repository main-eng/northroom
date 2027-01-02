# ADR-0037: Whoever runs a computer sets rules there that the person can't change

- A device that is paired controls the whole computer (ADR-0016, ADR-0036), and nobody but the
  person could forbid that. A company that has to answer for its computers can't allow it even for a
  trial. The owner asked what Northroom needs to be used at such a company, had Claude review it as
  that company's head of security, and said yes to this (2026-12-30; the plan is
  `Northroom/Plans/In progress/2026-12-30-company-switch`).
- **One file, `rules.json`, in a folder only an administrator can write to**
  (`northroom_link::rules`): `C:\Program Files\Northroom`, `/Library/Application Support/Northroom`,
  `/etc/northroom`. It says `{ "other_devices": false }`. The rule is named for what it forbids and
  not for phones or pairing, so a way in that comes later falls under it too. A later rule goes in
  the same file. `docs/company-rules.md` is the page for whoever sets it.
- **What it closes** (this amends ADR-0016, ADR-0019, ADR-0032 and ADR-0036): devices that dial in,
  computers this one opens, SSH either way, staying reachable while the app is closed, and notices
  to phones.
- **A link can't begin without asking.** Each way one begins, `Host::start`, `Client::connect`,
  `Client::through`, `Local::start`, `notice::post` and the one place that makes an endpoint, takes
  a `Permit`. Only `rules::permit` makes one, and it reads the file each time. Code that forgets to
  ask does not compile, and nothing old is believed. Checks spread over the menus would have missed
  one.
- **What can't be read or understood closes the links too**, and the dialog says that the file is
  broken. A key this version does not know is passed over and logged: it is a later version's. So a
  misspelt key turns nothing off, and the page for IT says how to see that it works.
- **It is heard of at once** (`crate::rules`). The folder is watched, or the one above it while
  there is none. When a rule comes, the link is let go of and opened again, which now opens nothing;
  terminals a phone watched get their own size back. What is paired stays paired, and is reached
  again once the rule is lifted. A host with no window leaves, and the one the system keeps (`stay`)
  waits for the rule to be lifted, since the system would else start it over and over.
- **Nothing new on screen.** Connect Device… stays, to say "Turned off by your company". Connect
  Over SSH… and Stay Reachable When Closed are not offered.
- **Windows is asked where programs are**, not the environment, which the person can change. And not
  `ProgramData`, where anyone may make a folder.
- **`NR_RULES` names a second folder for a check, and can only forbid more.** The plan had it only
  in builds made for checks. This is safer: the program that is checked is the one that ships, and a
  person who sets it can lock themselves out and no more.
- **Rejected:** a setting in `settings.json` (the person can change it back, so it is no rule);
  leaving it to the company's network to block the relays (two devices on one network still link); a
  Northroom for companies without pairing (a second product, and anyone could install the other
  one); Windows' policies in the registry and Apple's profiles (three ways for one rule; read them
  too once a company asks).
- **Limits:** an administrator can take the file away. Versions up to 1.27.0 don't read it, and the
  source is public, so a company also has to say which programs may run. That also answers a way
  round the review suspected and nobody has tried: a program of the person's own that makes Windows
  look for drive C: elsewhere. The other device isn't told why it can't get in.
