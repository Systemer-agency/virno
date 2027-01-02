import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// `AppSegmented`: a switch of modes or filters.
class AppSegmentedHarness extends Harness {
  AppSegmentedHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<AppSegmentedHarness>(
    'перемикач',
    _isSegmented,
    AppSegmentedHarness.new,
  );

  static bool _isSegmented(Widget w) => w is AppSegmented;

  /// The `SegmentedButton` (the key of `AppSegmented` is on it).
  Element get _button {
    final e = element;
    if (e.widget is SegmentedButton) return e;
    for (final d in descendantsOf(e)) {
      if (d.widget is SegmentedButton) return d;
    }
    throw HarnessFailure('$description: немає SegmentedButton.');
  }

  SegmentedButton<Object?> get _segmented =>
      _button.widget as SegmentedButton<Object?>;

  /// The text of a segment's label: the `Text` on its tile, inside the node
  /// `tab:<key>` of a segment with a text key.
  static String? _labelOf(Widget? label) => switch (label) {
    final Text t => t.data,
    final Semantics s => _labelOf(s.child),
    final SegmentChip c => _labelOf(c.child),
    _ => null,
  };

  List<String> get labels => [
    for (final s in _segmented.segments) _labelOf(s.label) ?? '',
  ];

  /// The label of the chosen segment.
  String? get selectedLabel {
    final b = _segmented;
    for (final s in b.segments) {
      if (b.selected.contains(s.value)) {
        return _labelOf(s.label);
      }
    }
    return null;
  }

  @override
  bool get isEnabled {
    if (!exists) return false;
    // Finds the `AppSegmented`: the element itself or the one around its
    // `SegmentedButton` (found by the key it passes down).
    AppSegmented<Object?>? segmented;
    if (element.widget case final AppSegmented<Object?> w) {
      segmented = w;
    } else {
      element.visitAncestorElements((a) {
        if (a.widget case final AppSegmented<Object?> w) {
          segmented = w;
          return false;
        }
        return true;
      });
    }
    return segmented?.isEnabled ?? false;
  }

  /// Whether the chosen segment shows a check mark (it must not).
  bool get showsSelectedIcon => _segmented.showSelectedIcon;

  /// The height of the switch.
  double get height =>
      tester.getSize(elementFinder(_button, description)).height;

  /// Clicks the segment [label].
  Future<void> select(String label) async {
    final seg = find.descendant(
      of: elementFinder(_button, description),
      matching: find.text(label),
    );
    if (seg.evaluate().isEmpty) {
      throw HarnessFailure(
        '$description: немає сегмента «$label». Є: ${shortList(labels)}.',
      );
    }
    await tester.tap(seg.first);
    await settle();
  }
}
