import SwiftUI

/// Local view state. `@State` is a macro the Command Line Tools cannot expand.
final class Box<T>: ObservableObject {
    @Published var v: T
    init(_ v: T) { self.v = v }
}

/// English or Indonesian, chosen in Settings or following the system.
func L(_ en: String, _ id: String) -> String {
    let chosen = UserDefaults.standard.string(forKey: "locale")
    let language = chosen ?? Locale.preferredLanguages.first ?? "en"
    return language.hasPrefix("id") ? id : en
}
