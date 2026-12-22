import SwiftUI

// What iOS 17 brought to SwiftUI, for iOS 16 too. From iOS 17 (and on the Mac) each is the system's own.

extension View {
    /// `onChange(of:initial:_:)`.
    @ViewBuilder func onChanged<V: Equatable>(of value: V, initial: Bool = false, _ action: @escaping (V, V) -> Void) -> some View {
        if #available(iOS 17, *) { onChange(of: value, initial: initial, action) } else { modifier(Changed(value: value, initial: initial, action: action)) }
    }

    func onChanged<V: Equatable>(of value: V, initial: Bool = false, _ action: @escaping () -> Void) -> some View {
        onChanged(of: value, initial: initial) { _, _ in action() }
    }

    /// `navigationDestination(isPresented:destination:)`; a sheet on iOS 16, whose stack redraws forever when one with a
    /// bound path (`PhoneHome`) gets a push that isn't in the path.
    @ViewBuilder func destination<D: View>(isPresented: Binding<Bool>, @ViewBuilder _ make: @escaping () -> D) -> some View {
        if #available(iOS 17, *) {
            navigationDestination(isPresented: isPresented, destination: make)
        } else {
            sheet(isPresented: isPresented) {
                NavigationStack {
                    make().toolbar { ToolbarItem(placement: .cancellationAction) { Button("Close") { isPresented.wrappedValue = false } } }
                }
            }
        }
    }

    /// `navigationDestination(item:destination:)`; a sheet on iOS 16, as above.
    @ViewBuilder func destination<T: Hashable, D: View>(item: Binding<T?>, @ViewBuilder _ make: @escaping (T) -> D) -> some View {
        if #available(iOS 17, *) {
            navigationDestination(item: item, destination: make)
        } else {
            destination(isPresented: Binding(get: { item.wrappedValue != nil }, set: { if !$0 { item.wrappedValue = nil } })) { if let i = item.wrappedValue { make(i) } }
        }
    }

    /// A symbol's bounce when `value` changes; iOS 16's symbols keep still.
    @ViewBuilder func bounces<V: Equatable>(_ value: V) -> some View {
        if #available(iOS 17, *) { symbolEffect(.bounce, value: value) } else { self }
    }
}

/// Read aloud by VoiceOver.
func announce(_ text: String) {
    if #available(iOS 17, *) { return AccessibilityNotification.Announcement(text).post() }
    #if os(iOS)
    UIAccessibility.post(notification: .announcement, argument: text)
    #endif
}

/// iOS 16's `onChange` calls the closure of the body before the change: `latest` has the current one's.
private struct Changed<V: Equatable>: ViewModifier {
    let value: V
    let initial: Bool
    let action: (V, V) -> Void
    @State private var latest = Latest()

    @MainActor private final class Latest {
        var action: ((V, V) -> Void)?
        var value: V?
    }

    func body(content: Content) -> some View {
        latest.action = action
        return content
            .onAppear {
                guard latest.value == nil else { return }
                latest.value = value
                if initial { action(value, value) }
            }
            .onChange(of: value, perform: { [latest] new in
                let old = latest.value ?? new
                latest.value = new
                latest.action?(old, new)
            })
    }
}

/// `ContentUnavailableView`: an icon and a title, centered.
struct Unavailable: View {
    let title: String
    let icon: String

    var body: some View {
        if #available(iOS 17, *) {
            ContentUnavailableView(title, systemImage: icon)
        } else {
            VStack(spacing: 12) {
                Image(systemName: icon).font(.system(size: 44)).foregroundStyle(.secondary)
                Text(title).font(.title2.bold()).multilineTextAlignment(.center)
            }
            .padding()
        }
    }
}

/// Whether the system lets Plaintext's passkeys sign in: on iOS 16 only Apple's own keychain can. There they're shown
/// with `passkeyNote`, and AutoFill has passwords only.
let passkeysWork = if #available(iOS 17, *) { true } else { false }
var passkeyNote: String { t("Passkeys need iOS 17 or iPadOS 17, so they can't sign you in on this device. They stay in your vault and work on your other devices.") }
