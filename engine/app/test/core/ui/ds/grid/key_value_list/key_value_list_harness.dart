import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// Drives `KeyValueList` / `KeyValueLine`: «назва — значення» pairs.
class KeyValueListHarness extends Harness {
  KeyValueListHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<KeyValueListHarness>(
    'пари «назва — значення»',
    _isList,
    KeyValueListHarness.new,
  );

  static bool _isList(Widget w) => w is KeyValueList;

  List<KeyValue> get _items => widgetAs<KeyValueList>().items;

  List<String> get labels => [for (final i in _items) i.label];

  /// The value shown for [label] (`—` for an empty one in the lines
  /// layout).
  String value(String label) {
    for (final i in _items) {
      if (i.label == label) return i.value.isEmpty ? '—' : i.value;
    }
    throw HarnessFailure(
      '$description: немає пари «$label». Є: ${shortList(labels)}.',
    );
  }

  /// Every pair, label → value.
  Map<String, String> get values => {for (final i in _items) i.label: i.value};

  /// The names of the pairs in the semantics tree (`KeyValue.id`), in
  /// order; a pair without one is left out.
  List<String> get ids => [for (final i in _items) ?i.id];

  /// The value of the pair named [id] (`KeyValue.id`), as shown.
  String valueById(String id) {
    for (final i in _items) {
      if (i.id == id) return i.value.isEmpty ? '—' : i.value;
    }
    throw HarnessFailure(
      '$description: немає пари з іменем «$id». Є: ${shortList(ids)}.',
    );
  }
}

/// `KeyValueLine`: one pair among other widgets.
class KeyValueLineHarness extends Harness {
  KeyValueLineHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<KeyValueLineHarness>(
    'пара «назва — значення»',
    _isLine,
    KeyValueLineHarness.new,
  );

  static bool _isLine(Widget w) => w is KeyValueLine;

  String get label => widgetAs<KeyValueLine>().label;
  String get value => widgetAs<KeyValueLine>().value;
}
