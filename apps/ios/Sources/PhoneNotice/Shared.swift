import Foundation
import Security

/// What the app keeps for its notification extension to read: in the keychain, in the one group
/// they share, and open while the phone is locked, since that is when a notice comes.
enum Shared {
    private static func query(_ name: String) -> [String: Any] {
        var query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: "northroom-phone-notices",
            kSecAttrAccount as String: name,
        ]
        // The group is named in each one's Info.plist.
        if let group = Bundle.main.object(forInfoDictionaryKey: "NoticeKeychainGroup") as? String {
            query[kSecAttrAccessGroup as String] = group
        }
        return query
    }

    static func load(_ name: String) -> Data? {
        var asked = query(name)
        asked[kSecReturnData as String] = true
        var found: CFTypeRef?
        guard SecItemCopyMatching(asked as CFDictionary, &found) == errSecSuccess else { return nil }
        return found as? Data
    }

    /// Keeps `data`, unless something is kept under the name already. Whether it did.
    @discardableResult
    static func add(_ data: Data, as name: String) -> Bool {
        var kept = query(name)
        kept[kSecValueData as String] = data
        kept[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
        return SecItemAdd(kept as CFDictionary, nil) == errSecSuccess
    }

    static func forget(_ name: String) {
        SecItemDelete(query(name) as CFDictionary)
    }
}
