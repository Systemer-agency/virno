// A typed place in a screen where client modules add what only they know. The
// screen that accepts additions declares its slot next to itself
// (`<host>_slots.dart` of its feature), so the client core knows no feature
// types.

/// A place in a host screen where modules add what only they know: a document
/// form extension, a dashboard panel, a processor screen. [name] is unique
/// among slots (`<host>.<place>`); the value type [T] is what the host renders.
final class Slot<T extends Object> {
  const Slot(this.name);

  final String name;

  /// An addition for every host object (every document type, every dashboard).
  Contribution add(T value) => Contribution._(this, null, value);

  /// An addition for the server object [code] only: a document or catalog
  /// type, a processor, a closing step, a regulated form.
  Contribution on(String code, T value) => Contribution._(this, code, value);

  @override
  String toString() => 'Slot<$T>($name)';
}

/// What one module adds to one [slot]: for every host object when [code] is
/// `null`, otherwise for the object [code]. Created only by [Slot.add] and
/// [Slot.on], so [value] always has the slot's type.
final class Contribution {
  const Contribution._(this.slot, this.code, this.value);

  final Slot<Object> slot;
  final String? code;
  final Object value;
}
