import Foundation
import PhoneLink

/// The person's devices are one set (`DeviceSet`): what this phone knows of it, tells each computer
/// and hears from them. A phone that reads a new computer's code tells it of the others, and them of
/// it, so nothing is paired twice.
extension Phone {
    /// The person's computers in the order of their names, whichever is shown.
    public var computers: [Computer] {
        ([computer].compactMap { $0 } + others).sorted { ($0.name, $0.key) < ($1.name, $1.key) }
    }

    /// This phone and the computers it knows, for a computer to be told.
    var devices: DeviceSet? {
        guard let key = Link.publicKey(of: keep.secret()) else { return nil }
        let own = DeviceSet.Member(key: key, name: Phone.deviceName, joined: keep.joined)
        let known = ([computer].compactMap { $0 } + others).compactMap(\.member).sorted { $0.key < $1.key }
        return DeviceSet(members: [own] + known, gone: keep.gone.isEmpty ? nil : keep.gone)
    }

    /// What this phone says as it leaves the person's devices: that it is out itself.
    var leaves: DeviceSet? {
        guard let own = devices?.members.first else { return nil }
        return DeviceSet(members: [own], gone: [.init(key: own.key, when: max(DeviceSet.now(), own.joined))])
    }

    /// Whether a computer that turned this phone away for the reason `why` means that the person took
    /// it out, at `when`. Not one that has only not heard that it was paired again since.
    func isOut(_ why: String, since when: UInt64?) -> Bool {
        why == "taken-out" && keep.joined <= when ?? .max
    }

    /// Tells the computer that is shown who the devices are, unless it was told the same.
    func tellSet() {
        guard can.contains("set"), let link, let devices, devices != setTold else { return }
        setTold = devices
        Task { try? await link.ask(.set(devices)) }
    }

    /// The computer with `key` said who the devices are. It names itself first.
    func heard(_ said: DeviceSet, from key: String) {
        guard take(over: said, from: key) else { return }
        tellSet()
        tellOthers()
    }

    /// Goes by what the computer with `key` said, where it is that one which says it.
    private func take(over said: DeviceSet, from key: String) -> Bool {
        guard let teller = said.members.first, teller.at?.key == key,
            let own = Link.publicKey(of: keep.secret())
        else { return false }
        for gone in said.gone ?? [] where gone.key != own { tookOut(gone) }
        for member in said.members {
            // The devices need not have the same time: each goes by the latest any of them knows.
            if member.key == own { keep.joined = max(keep.joined, member.joined) }
            learn(member, byItself: member == teller)
        }
        return true
    }

    /// `member` is one of the person's devices. Computers are kept; the rest is for them to know.
    private func learn(_ member: DeviceSet.Member, byItself: Bool) {
        let isBack = { (gone: DeviceSet.Gone) in gone.key == member.key && gone.when < member.joined }
        if keep.gone.contains(where: isBack) { keep.gone.removeAll(where: isBack) }
        guard let at = member.at else { return }
        if var shown = computer, shown.key == at.key {
            shown.learn(member, byItself: byItself)
            guard shown != computer else { return }
            computer = shown
            keep.computer = shown
            return
        }
        if let index = others.firstIndex(where: { $0.key == at.key }) {
            others[index].learn(member, byItself: byItself)
        } else if !keep.gone.contains(where: { $0.key == member.key }),
            let new = Computer(member: member)
        {
            others.append(new)
        }
        if keep.others != others { keep.others = others }
    }

    /// Another device took one out: a computer among them is shown here no more.
    private func tookOut(_ gone: DeviceSet.Gone) {
        guard !keep.gone.contains(where: { $0.key == gone.key && $0.when >= gone.when }) else { return }
        let known = ([computer].compactMap { $0 } + others).first { $0.device == gone.key }
        guard (known?.joined ?? 0) <= gone.when else { return }
        guard let known else { return keep.gone = keep.gone.filter { $0.key != gone.key } + [gone] }
        // The one on screen says itself that it is out, when it is asked next.
        if known.key != computer?.key { takeOut(known, at: gone.when) }
    }

    /// `left`, which is not on screen, is no longer one of the person's devices since `when`.
    func takeOut(_ left: Computer, at when: UInt64) {
        if let key = left.device {
            keep.gone = keep.gone.filter { $0.key != key } + [DeviceSet.Gone(key: key, when: when)]
        }
        letGo(of: left)
    }

    /// Nothing is kept of `left`, which is not on screen.
    func letGo(of left: Computer) {
        others.removeAll { $0.key == left.key }
        keep.others = others
        keep.forget(aside: left.key)
    }

    /// Tells each other computer who the devices are when that is news to it, over a link made for
    /// this alone. One that is not there now is told when the phone is next in use.
    func tellOthers() {
        telling?.cancel()
        telling = Task { [weak self] in
            for other in self?.others ?? [] {
                guard let self, let link = self.link, !Task.isCancelled else { return }
                guard let devices = self.devices, self.keep.setsTold[other.key] != devices else { continue }
                await self.tell(devices, to: other, beside: link)
            }
        }
    }

    private func tell(_ devices: DeviceSet, to other: Computer, beside link: Link) async {
        do {
            let said = try await within(seconds: 15) {
                let aside = try await Link(beside: link, to: other)
                defer { Task { await aside.close() } }
                _ = try await aside.greet(code: nil, deviceName: Phone.deviceName)
                guard await aside.can.contains("set") else { return DeviceSet?.none }
                try await aside.ask(.set(devices))
                while true { if case .set(let said) = try await aside.next() { return said } }
            }
            // One from before devices were a set was told nothing: it may take that once it is newer.
            guard !Task.isCancelled, let said else { return }
            keep.setsTold[other.key] = devices
            // What is new goes to the one that is on screen.
            if take(over: said, from: other.key) { tellSet() }
        } catch LinkError.refused(let why, let when) where isOut(why, since: when) {
            if other.key != computer?.key { letGo(of: other) }
        } catch {
            // Not there, or slow: next time.
        }
    }
}
