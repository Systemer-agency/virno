/// A `doc.list {where}` condition on a search key of a document header: a field
/// the metadata marks `key: true`. The server looks it up by the index of the
/// key; a field without `key` is rejected (1001 «поле не індексоване»).
class KeyCond {
  const KeyCond._(this._op, this._value);

  /// The field equals [value] (`null` means the field is blank).
  const KeyCond.eq(Object? value) : this._('eq', value);

  /// The field is one of [values] (with no values, nothing matches).
  const KeyCond.oneOf(List<Object?> values) : this._('in', values);

  /// The field is none of [values] (a blank field matches).
  const KeyCond.noneOf(List<Object?> values) : this._('notIn', values);

  /// The field is blank.
  const KeyCond.blank() : this._('blank', true);

  /// The field is filled and not less than [value] (a date, a month, a code).
  const KeyCond.atLeast(Object value) : this._('gte', value);

  /// The field is filled and not greater than [value] (a date, a month, a code).
  const KeyCond.atMost(Object value) : this._('lte', value);

  final String _op;
  final Object? _value;

  /// The wire form: `{"eq": …}`, `{"in": […]}`, `{"notIn": […]}`, `{"blank": true}`,
  /// `{"gte": …}`, `{"lte": …}`.
  Map<String, Object?> toJson() => {_op: _value};
}
