# ADR-0036: A person's devices are one set, paired once

- The owner moved his work to a new computer and asked why it could not be picked on that computer
  or on the phone, only on the laptop: "I feel like this whole connection setup was overly complex"
  (2026-12-29). Each pairing went one way, between two devices, and nothing on screen said so. Three
  devices took up to six pairings, and he had made one. The board is
  `Northroom/Plans/In progress/2026-12-29-one-set-of-devices`, with the 29 things that went wrong
  that day.
- **Pairing is with the set** (`remote::set`). Two devices that pair know each other both ways, and
  each tells the other of every other one: who it is, where it is reached, and who was taken out. A
  phone that knows the laptop and scans the new computer's code is all it takes for three devices to
  know each other. The messages are in `docs/phone-link.md`.
- **Every device in the set may open and control every computer in it.** That is what the person had
  to build by hand before, and it is also the price: one lost phone reaches all of them. So
  forgetting a device on any computer takes it out everywhere, and is remembered, or a computer that
  was off would bring it back. One that is off lets the forgotten device in until it is linked
  again. The devices' clocks differ, and a device is out when it was forgotten after it was last
  paired: so all go by the latest time of pairing any of them knows, and forgetting it, or pairing
  it again, is dated after what is known, not by the clock alone. A device that already knows others
  was paired when it came to know them, not when it pairs one more: one that was forgotten and has
  not heard would else come back by that. And a computer that turns a forgotten device away says
  when it was forgotten: one that was paired again since asks again, as that computer has only not
  heard.
- **Who may change the set** is who may work here already: a device this computer lets in, which can
  start a shell here, and the computer the person just paired this one with. So the set gives no one
  a power they lacked on the computer that hears it.
- **An update alone gives no one more.** Computers paired one way before this stay that way until
  paired again, or until a phone that knows both has reached both.
- **The code's window has two buttons, Copy link and Paste link.** A computer has no camera, so the
  link has to be carried to it as text. ⌘V and Ctrl+V did that before, and nothing said so: the
  owner had the link on the new computer and "[didn't] see the menu bar to paste it". A pasted link
  asks "Connect to …?" first and Return says no, as the one who sent that link gets the whole
  computer. When it is done the dialog says so, and when a code is used up it says that and what to
  do.
- **Rejected:** computers on the same network finding each other by themselves, which the board had
  first. macOS asks for a permission for it, Windows Firewall for another, and many networks block
  it. It would also show a computer's name to everyone in a café. An account that knows the devices:
  it needs a server of ours that could let itself in (ADR-0007). One key shared by all devices: a
  lost phone could then not be taken out alone.
- **Checked** by `scripts/devices-check.py`: three copies of the app with homes of their own, paired
  in two steps with the buttons a person uses, after which each opens the two others and lets them
  in. On 2026-12-29 the owner's iPhone scanned the code of a Mac, and the Mac, a Windows PC and the
  iPhone then knew each other. **Not checked:** a Linux computer among them.
