import 'dart:collection';

import 'package:flutter/foundation.dart';

import '../../models/meta.dart';
import '../../validation/validation_errors.dart';

/// The values of a simple form, a dialog of a few fields (`showFormDialog`):
/// what was typed, what changed and the messages under the fields. A document
/// and a catalog card keep their values in their own editors and pass them to
/// `FormBuilder` directly.
///
/// The values are in the app's wire form: a reference keeps its representation
/// next to it under `<name>$` (`FieldMeta.reprKey`), as the data of a catalog
/// item and the header of a document do. Keys the form has no field for are
/// kept as received.
class FormModel extends ChangeNotifier {
  FormModel({required this._fields, Map<String, Object?> initial = const {}})
    : _initial = Map.of(initial),
      _values = Map.of(initial);

  final List<FieldMeta> _fields;
  final Map<String, Object?> _initial;
  final Map<String, Object?> _values;
  ValidationErrors? _errors;

  /// The current values: the initial ones with every change applied.
  Map<String, Object?> get values => UnmodifiableMapView(_values);

  /// The representations of the references (`name` → «ТОВ «Альфа»»).
  Map<String, String> get reprs => {
    for (final f in _fields)
      if (_values[f.reprKey] case final String repr) f.name: repr,
  };

  /// Whether any field value differs from its initial one; empty text and no
  /// value count as the same. A model without [_fields] (its form supplies the
  /// fields itself) compares every value it holds.
  bool get changed => _fields.isEmpty
      ? {
          ..._values.keys,
          ..._initial.keys,
        }.any((k) => !k.endsWith(r'$') && !_same(_values[k], _initial[k]))
      : _fields.any((f) => !_same(_values[f.name], _initial[f.name]));

  /// Marks the current values as stored (the page wrote them and the server
  /// answered with them), so the form counts as unchanged from here on. Pass
  /// [stored], the values from the response, when the server changed them.
  void accept([Map<String, Object?>? stored]) {
    if (stored != null) {
      _values
        ..clear()
        ..addAll(stored);
    }
    _initial
      ..clear()
      ..addAll(_values);
    notifyListeners();
  }

  /// The messages under the fields (a failed save, the check of the
  /// required fields).
  ValidationErrors? get errors => _errors;
  set errors(ValidationErrors? value) {
    _errors = value;
    notifyListeners();
  }

  /// Sets [field] to [value] (and its representation [repr]). A new value
  /// removes that field's messages, since the user is correcting it.
  void set(String field, Object? value, {String? repr, bool commit = true}) {
    // A field that only committed what it held (it lost the focus) keeps its
    // message.
    final same = _same(_values[field], value);
    _values[field] = value;
    final reprKey = '$field\$';
    if (repr != null || _values.containsKey(reprKey)) _values[reprKey] = repr;
    final errors = _errors;
    if (!same && errors != null && errors.forField(field).isNotEmpty) {
      _errors = ValidationErrors([
        for (final e in errors.all)
          if (e.headerField != field) e,
      ]);
    }
    notifyListeners();
  }

  static Object? _normal(Object? v) => v is String && v.isEmpty ? null : v;

  static bool _same(Object? a, Object? b) {
    final x = _normal(a);
    final y = _normal(b);
    if (x is List && y is List) return listEquals(x, y);
    if (x is Map && y is Map) return mapEquals(x, y);
    return x == y;
  }
}
