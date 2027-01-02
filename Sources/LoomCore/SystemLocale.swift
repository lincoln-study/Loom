import Foundation
#if os(Windows)
import WinSDK
#endif

enum SystemLocale {
    enum Category: String {
        case dates = "LC_TIME"
        case numbers = "LC_NUMERIC"
    }

    static var dates: Locale { user(.dates) }
    static var numbers: Locale { user(.numbers) }

    private static func user(_ category: Category) -> Locale {
        #if canImport(ObjectiveC)
        return .current
        #elseif os(Windows)
        var name = [WCHAR](repeating: 0, count: Int(LOCALE_NAME_MAX_LENGTH))
        guard GetUserDefaultLocaleName(&name, Int32(name.count)) > 0 else { return .current }
        let text = String(decoding: name.prefix { $0 != 0 }, as: UTF16.self)
        return windows(text, time: category == .dates ? shortTime() : "") ?? .current
        #else
        return posix(category, in: ProcessInfo.processInfo.environment) ?? .current
        #endif
    }

    static func posix(_ category: Category, in environment: [String: String]) -> Locale? {
        let pairs: [Value] = environment.map { .list([.string($0.key), .string($0.value)]) }
        return readLocale([.string("systemLocale"), .string("posix"), .string(category.rawValue), .list(pairs)])
    }

    #if os(Windows)
    private static func shortTime() -> String {
        var text = [WCHAR](repeating: 0, count: 80)
        guard GetLocaleInfoEx(nil, LCTYPE(LOCALE_SSHORTTIME), &text, Int32(text.count)) > 0 else { return "" }
        return String(decoding: text.prefix { $0 != 0 }, as: UTF16.self)
    }
    #endif

    static func windows(_ name: String, time: String = "") -> Locale? {
        guard let plain = readLocale([.string("systemLocale"), .string("windows"), .string(name)]) else { return nil }
        let wants24 = time.contains("H")
        guard !time.isEmpty, uses24Hours(plain) != wants24 else { return plain }
        let clocked = Locale(identifier: plain.identifier + "@hours=" + (wants24 ? "h23" : "h12"))
        return uses24Hours(clocked) == wants24 ? clocked : plain
    }

    private static func uses24Hours(_ locale: Locale) -> Bool {
        let formatter = DateFormatter()
        formatter.locale = locale
        formatter.dateStyle = .none
        formatter.timeStyle = .short
        return formatter.dateFormat.contains("H")
    }

    private static func readLocale(_ args: [Value]) -> Locale? {
        guard var reader = loomPageAsk(args), reader.byte() == 1,
              let language = reader.text(), let identifier = reader.text(),
              Locale.isoLanguageCodes.contains(language) else { return nil }
        return Locale(identifier: identifier)
    }
}
