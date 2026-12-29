import Foundation

/// The person's devices, as one of them knows them (`remote::set` on the computer): they are one
/// set, so a device paired with one of them is known to all.
public struct DeviceSet: Codable, Equatable, Sendable {
    /// Where a computer is reached.
    public struct At: Codable, Equatable, Sendable {
        /// The public key it is dialled by.
        public var key: String
        public var relay: String?
        public var direct: [String]?

        public init(key: String, relay: String? = nil, direct: [String]? = nil) {
            self.key = key
            self.relay = relay
            self.direct = direct
        }
    }

    public struct Member: Codable, Equatable, Sendable {
        /// The public key it dials others with. A computer has another, by which it is dialled.
        public var key: String
        public var name: String
        /// When it was paired last, in milliseconds since 1970; 0 when that is not known.
        public var joined: UInt64
        /// `nil` for a phone, which nothing dials.
        public var at: At?

        public init(key: String, name: String, joined: UInt64, at: At? = nil) {
            self.key = key
            self.name = name
            self.joined = joined
            self.at = at
        }
    }

    /// A device the person took out. Told on, or one that had not heard yet would bring it back.
    public struct Gone: Codable, Equatable, Sendable {
        public var key: String
        /// When, in milliseconds since 1970. Pairing it again later than this brings it back.
        public var when: UInt64

        public init(key: String, when: UInt64) {
            self.key = key
            self.when = when
        }
    }

    /// The device that says so is the first.
    public var members: [Member]
    public var gone: [Gone]?

    public init(members: [Member], gone: [Gone]? = nil) {
        self.members = members
        self.gone = gone
    }

    /// Now, in milliseconds since 1970.
    public static func now() -> UInt64 { UInt64(max(0, Date().timeIntervalSince1970 * 1000)) }

    var fields: [String: Any] {
        let encoded = (try? JSONEncoder().encode(self)).flatMap { try? JSONSerialization.jsonObject(with: $0) }
        return encoded as? [String: Any] ?? [:]
    }
}

extension Computer {
    /// `member` of the person's devices, when it is a computer.
    public init?(member: DeviceSet.Member) {
        guard let at = member.at, Invite.isKey(at.key) else { return nil }
        key = at.key
        name = member.name
        relay = at.relay
        direct = at.direct ?? []
        device = member.key
        joined = member.joined
    }

    /// Itself as one of the person's devices, once it has said by which key it dials others.
    public var member: DeviceSet.Member? {
        device.map {
            DeviceSet.Member(
                key: $0, name: name, joined: joined ?? 0,
                at: DeviceSet.At(key: key, relay: relay, direct: direct.isEmpty ? nil : direct))
        }
    }

    /// Goes by what is told of it, and by where it says itself that it is (`byItself`).
    public mutating func learn(_ member: DeviceSet.Member, byItself: Bool) {
        device = member.key
        joined = max(joined ?? 0, member.joined)
        guard byItself, let at = member.at else { return }
        relay = at.relay ?? relay
        // Where it was reached last stays the first to dial.
        for address in at.direct ?? [] where !direct.contains(address) { direct.append(address) }
        direct = Array(direct.prefix(Computer.addressesMost))
    }
}
