import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// Drives `SplitButton`, as well as `PrintButton` built on it and the button of
/// an `AppAction` with a menu («Провести ▾», «Записати і закрити ▾»): the
/// default action and the arrow that opens the menu of variants.
class SplitButtonHarness extends Harness {
  SplitButtonHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<SplitButtonHarness>(
    'кнопка з меню',
    _isSplit,
    SplitButtonHarness.new,
  );

  static bool _isSplit(Widget w) => w is SplitButton;

  /// The default action («Друк»).
  ButtonHarness get main => at(ButtonHarness.kind, 0);

  /// The key of the main part (`action-post`, `doc-print-default`).
  Key? get mainKey => main.element.widget.key;

  /// The arrow that opens the menu.
  ButtonHarness get arrow => at(ButtonHarness.kind, 1);

  bool get isBusy => main.isBusy;

  /// The label of the main part («Провести»).
  String get label => main.label;

  /// The tooltip of the main part: what it does, with its key.
  String? get tooltip => main.tooltip;

  /// The look of the main part: filled for the primary action of its area.
  ButtonLook get look => main.look;

  /// Whether the arrow can open the menu.
  bool get canOpenMenu => arrow.isEnabled;

  @override
  bool get isEnabled => main.isEnabled;

  /// Opens the menu of the variants (on the screen: [MenuHarness]).
  Future<MenuHarness> openMenu() async {
    await arrow.tap();
    return MenuHarness(tester);
  }

  @override
  Future<void> tap() => main.tap();
}
