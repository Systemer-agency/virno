import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// `TitledCard`: a card with a title, commands and a body.
class TitledCardHarness extends Harness {
  TitledCardHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<TitledCardHarness>(
    'картка',
    _isCard,
    TitledCardHarness.new,
  );

  static bool _isCard(Widget w) => w is TitledCard;

  TitledCard get _card => widgetAs<TitledCard>();

  String get title => _card.title;
  String? get subtitle => _card.subtitle;
  bool get isExpandable => _card.expandable;

  /// The title row (`SectionTitle`).
  SectionTitleHarness get heading => first(SectionTitleHarness.kind);

  /// The commands at the right of the title.
  List<ButtonHarness> get actions => [
    for (var i = 0; i < _card.actions.length; i++)
      child(
        ButtonHarness.kind,
        ComputedFinder(() {
          if (!exists) return const [];
          final a = _card.actions;
          return i < a.length ? find.byWidget(a[i]).evaluate() : const [];
        }, 'команда №${i + 1}'),
        'команда №${i + 1}',
      ),
  ];

  /// The body (the card's `child`).
  WidgetHarness get body => child(
    WidgetHarness.kind,
    ComputedFinder(
      () => exists ? find.byWidget(_card.child).evaluate() : const [],
      'тіло картки',
    ),
    'тіло',
  );

  /// Whether an expandable card shows its body.
  bool get isExpanded => body.exists;

  /// Opens or closes an expandable card (a click on its title).
  Future<void> toggle() => heading.tap();
}
