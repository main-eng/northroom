import Foundation
import IrohLib

/// Why a link could not be made or ended, or a message was not sent.
public enum LinkError: Error, Equatable {
    case badAddress
    /// `when` the person took this device out, in milliseconds since 1970, where that is why.
    case refused(why: String, when: UInt64? = nil)
    case closed
    /// The message is longer than the computer takes (`Link.mostMessageBytes`), which would end
    /// the link: it was not sent, and the link stays.
    case tooLong
}

/// One open link to a computer: messages each way, each sent as its length (four bytes,
/// big-endian) and then its bytes.
public actor Link {
    /// The protocol both sides name to connect.
    static let alpn = Data("northroom/1".utf8)
    /// The longest message either side accepts.
    static let mostMessageBytes: UInt32 = 4 * 1024 * 1024

    private let endpoint: Endpoint
    /// Whether another link has the same `endpoint`, which then stays when this one is closed.
    private let isAside: Bool
    private let connection: Connection
    private let send: SendStream
    private let receive: RecvStream
    /// The messages the computer said it takes beyond the first set, once greeted.
    public private(set) var can: Set<String> = []
    /// What the computer calls a file now, by what this device calls it (`call`).
    private var names: [String: String] = [:]

    /// Dials `computer` as the device whose private key is `secret` (32 bytes).
    public init(secret: Data, computer: Computer) async throws {
        let builder = EndpointBuilder()
        // No address is published or looked up: the pairing link gave the computer's.
        builder.applyMinimal()
        try builder.secretKey(bytes: secret)
        if let relay = computer.relay {
            builder.relayMode(mode: try RelayMode.customFromUrls(urls: [relay]))
        } else {
            builder.relayMode(mode: RelayMode.disabled())
        }
        endpoint = try await builder.bind()
        isAside = false
        connection = try await endpoint.connect(addr: try Link.address(of: computer), alpn: Link.alpn)
        let stream = try await connection.openBi()
        send = stream.send()
        receive = stream.recv()
    }

    /// Dials `computer` as the same device as `other` does, for a word with it while that link stays.
    /// A relay carries only one endpoint of a key, so the two share theirs.
    public init(beside other: Link, to computer: Computer) async throws {
        endpoint = other.endpoint
        isAside = true
        connection = try await endpoint.connect(addr: try Link.address(of: computer), alpn: Link.alpn)
        let stream = try await connection.openBi()
        send = stream.send()
        receive = stream.recv()
    }

    private static func address(of computer: Computer) throws -> EndpointAddr {
        guard let key = Data(hex: computer.key), key.count == 32 else { throw LinkError.badAddress }
        return EndpointAddr(
            id: try EndpointId.fromBytes(bytes: key), relayUrl: computer.relay, addresses: computer.direct)
    }

    /// The public key of the device whose private key is `secret`, as computers know it.
    public static func publicKey(of secret: Data) -> String? {
        let key = try? SecretKey.fromBytes(bytes: secret).public().toBytes()
        return key?.map { String(format: "%02x", $0) }.joined()
    }

    /// A new private key for this device, to keep and reuse.
    public static func newSecret() -> Data {
        SecretKey.generate().toBytes()
    }

    /// Sends `ask`. Throws `LinkError.tooLong`, sending nothing, when it is longer than the
    /// computer takes.
    public func ask(_ ask: Ask) async throws {
        try await send.writeAll(buf: try Link.framed(ask.encoded(names)))
    }

    /// Calls `file` `name` to the computer from now on, and what the computer says of `name` is of
    /// `file`: one that was written anew has another name once the computer's app started again, and
    /// what shows it here does not.
    public func call(_ file: String, _ name: String) {
        names[file] = name
    }

    /// `bytes` as one message on the stream: its length as four bytes, big-endian, then itself.
    /// Throws `LinkError.tooLong` for one longer than either side takes: the computer ends a link
    /// that sends one.
    static func framed(_ bytes: Data) throws -> Data {
        guard bytes.count <= Int(Link.mostMessageBytes) else { throw LinkError.tooLong }
        var length = UInt32(bytes.count).bigEndian
        return Data(bytes: &length, count: 4) + bytes
    }

    /// The message `bytes`, with a file the computer has another name for called as it is here.
    private func calledHere(_ bytes: Data) -> Data {
        guard !names.isEmpty, var told = try? JSONSerialization.jsonObject(with: bytes) as? [String: Any],
            let name = told["file"] as? String, let file = names.first(where: { $0.value == name })?.key
        else { return bytes }
        told["file"] = file
        return (try? JSONSerialization.data(withJSONObject: told)) ?? bytes
    }

    /// The computer's next message this version knows. Throws `LinkError.closed` when the link
    /// has ended.
    public func next() async throws -> Tell {
        while true {
            guard let header = try? await receive.readExact(size: 4), header.count == 4 else {
                throw LinkError.closed
            }
            let length = header.reduce(UInt32(0)) { $0 << 8 | UInt32($1) }
            guard length <= Link.mostMessageBytes,
                let bytes = try? await receive.readExact(size: length)
            else { throw LinkError.closed }
            if let tell = Tell(calledHere(bytes)) {
                return tell
            }
        }
    }

    /// The computer's addresses on the direct ways there, the one in use first.
    public var reachedAt: [String] {
        let direct = connection.paths().filter(\.isIp)
        return (direct.filter(\.isSelected) + direct.filter { !$0.isSelected }).map(\.remoteAddr)
    }

    /// Pairs with the code from the pairing link, or as an already paired device says hello.
    /// Returns the computer's name. Throws `LinkError.refused` when turned away. `asks` go with
    /// the greeting, so what is wanted first does not wait for its answer to come back.
    public func greet(code: String?, deviceName: String, with asks: [Ask] = []) async throws -> String {
        if let code {
            try await ask(.pair(code: code, name: deviceName))
            _ = try await welcomed()
        }
        try await ask(.hello)
        for one in asks { try await ask(one) }
        return try await welcomed()
    }

    private func welcomed() async throws -> String {
        switch try await next() {
        case .welcome(let host, let can):
            self.can = Set(can)
            return host
        case .refused(let why, let when): throw LinkError.refused(why: why, when: when)
        default: throw LinkError.closed
        }
    }

    public func close() async {
        try? await send.finish()
        try? connection.close(errorCode: 0, reason: Data("closed".utf8))
        if !isAside { try? await endpoint.close() }
    }
}
