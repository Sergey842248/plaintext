import Combine
import Observation
import SwiftUI

/// `@Observable`, which starts with iOS 17, for iOS 16 as well. From iOS 17 (and on the Mac) a change redraws only the
/// views whose body read that property, as `@Observable`'s does; on iOS 16 it redraws every view of the object
/// (`ObservableObject`). So views take the object as `@EnvironmentObject` or `@ObservedObject`, which iOS 17 needs
/// only for the reference: nothing sends `objectWillChange` there. Writing an equal value redraws nothing.
@propertyWrapper
struct Tracked<Value> {
    private var value: Value
    private let same: ((Value, Value) -> Bool)?
    private let signal: AnyObject? = if #available(iOS 17, *) { Signal() } else { nil }

    init(wrappedValue: Value) { (value, same) = (wrappedValue, nil) }
    init(wrappedValue: Value) where Value: Equatable { (value, same) = (wrappedValue, { $0 == $1 }) }

    @available(*, unavailable, message: "@Tracked is for a class's properties")
    var wrappedValue: Value {
        get { fatalError() }
        set { fatalError() }
    }

    static subscript<T: ObservableObject>(_enclosingInstance object: T, wrapped _: ReferenceWritableKeyPath<T, Value>, storage storage: ReferenceWritableKeyPath<T, Self>) -> Value
        where T.ObjectWillChangePublisher == ObservableObjectPublisher {
        get {
            if #available(iOS 17, *) { object[keyPath: storage].read() }
            return object[keyPath: storage].value
        }
        set {
            if let same = object[keyPath: storage].same, same(object[keyPath: storage].value, newValue) { return }
            if #available(iOS 17, *) {
                object[keyPath: storage].value = newValue
                object[keyPath: storage].changed()
            } else {
                object.objectWillChange.send()
                object[keyPath: storage].value = newValue
            }
        }
    }

    @available(iOS 17, *)
    private func read() { _ = (signal as? Signal)?.turn }
    @available(iOS 17, *)
    private func changed() { (signal as? Signal)?.turn += 1 }
}

/// What the views that read a property observe, once per property.
@available(iOS 17, *)
@Observable
private final class Signal { var turn = 0 }
