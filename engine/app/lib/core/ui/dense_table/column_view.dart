/// The user's choice of table columns: which ones show and in what order, like
/// «Змінити форму» in BAS. It is kept in `ui.prefs` as `view.<id>`
/// (`UiPrefKeys.columnView`), per user, the same on every device.
///
/// The view identifies columns by their keys (`GridColumn.key`), not by
/// position, so the choice survives a new column in the table. A column the
/// view does not know is placed where the table puts it, after the column that
/// precedes it there, and shows unless the table hides it by default
/// (`GridColumn.hiddenByDefault`). The key of a column no longer in the table
/// is skipped.
library;

/// One column as the chooser and the view see it.
typedef ColumnChoice = ({String key, String label, bool shown});

class ColumnView {
  const ColumnView({required this.order, this.hidden = const {}});

  /// Every column the user saw in the chooser, in the chosen order.
  final List<String> order;

  /// The columns of [order] that the user hid.
  final Set<String> hidden;

  /// The view built from the [choices] the chooser returns.
  factory ColumnView.of(List<ColumnChoice> choices) => ColumnView(
    order: [for (final c in choices) c.key],
    hidden: {
      for (final c in choices)
        if (!c.shown) c.key,
    },
  );

  /// The view read from the stored value (`{"order": [...], "hidden": [...]}`);
  /// `null` (the default view) if there is none or the value has a different
  /// shape.
  static ColumnView? fromJson(Object? json) {
    if (json is! Map) return null;
    final order = json['order'];
    if (order is! List) return null;
    final hidden = json['hidden'];
    return ColumnView(
      order: [
        for (final k in order)
          if (k is String) k,
      ],
      hidden: {
        if (hidden is List)
          for (final k in hidden)
            if (k is String) k,
      },
    );
  }

  Map<String, Object?> toJson() => {
    'order': order,
    'hidden': [
      for (final k in order)
        if (hidden.contains(k)) k,
    ],
  };

  /// The columns of a table in the order and with the visibility of [view]
  /// (`null` is the default: the order of the table, without the columns hidden
  /// by default). [columns] gives the key and the label of every column in the
  /// order of the table, and [hiddenByDefault] names those the table does not
  /// show unless asked. Every column of the table is in the result exactly
  /// once.
  static List<ColumnChoice> apply(
    List<({String key, String label})> columns, {
    Set<String> hiddenByDefault = const {},
    ColumnView? view,
  }) {
    if (view == null) {
      return [
        for (final c in columns)
          (key: c.key, label: c.label, shown: !hiddenByDefault.contains(c.key)),
      ];
    }
    final byKey = {for (final c in columns) c.key: c};
    final known = view.order.toSet();
    final out = <ColumnChoice>[
      for (final k in view.order)
        if (byKey[k] case final c?)
          (key: c.key, label: c.label, shown: !view.hidden.contains(k)),
    ];
    // A column the view does not know: after the column that precedes it in the
    // table, the first one at the start.
    for (var i = 0; i < columns.length; i++) {
      final c = columns[i];
      if (known.contains(c.key)) continue;
      var at = 0;
      for (var j = i - 1; j >= 0; j--) {
        final before = out.indexWhere((o) => o.key == columns[j].key);
        if (before >= 0) {
          at = before + 1;
          break;
        }
      }
      out.insert(at, (
        key: c.key,
        label: c.label,
        shown: !hiddenByDefault.contains(c.key),
      ));
    }
    return out;
  }
}
