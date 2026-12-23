import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// `DsFieldButton`: a button inside a field (calendar, «…», clear).
class DsFieldButtonHarness extends Harness {
  DsFieldButtonHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<DsFieldButtonHarness>(
    'кнопка в полі',
    _isFieldButton,
    DsFieldButtonHarness.new,
  );

  static bool _isFieldButton(Widget w) => w is DsFieldButton;

  /// The tooltip as shown: with the key for the mouse («Вибрати (F4)»),
  /// without it in the touch mode («Вибрати»).
  String get tooltip => widgetAs<DsFieldButton>().tooltipIn(element);

  /// What the button does, without its key («Вибрати»).
  String get action => widgetAs<DsFieldButton>().tooltip;
  IconData get icon => widgetAs<DsFieldButton>().icon;

  @override
  bool get isEnabled => exists && widgetAs<DsFieldButton>().onPressed != null;

  /// The size of its `IconButton` (24 × 24).
  Size get buttonSize => tester.getSize(inside(find.byType(IconButton)).first);

  /// Whether an `ExcludeFocus` wraps the component from outside (it must be
  /// inside the component instead).
  bool get isWrappedInExcludeFocus =>
      element.findAncestorWidgetOfExactType<ExcludeFocus>() != null;

  @override
  Future<void> tap() async {
    await tester.tap(inside(find.byType(IconButton)).first);
    await settle();
  }
}

/// Drives `DsFieldInfoButton`, the «ⓘ» of a field in touch mode; tapping it
/// shows the field's whole hint.
class DsFieldInfoButtonHarness extends Harness {
  DsFieldInfoButtonHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<DsFieldInfoButtonHarness>(
    'підказка поля',
    _isInfo,
    DsFieldInfoButtonHarness.new,
  );

  static bool _isInfo(Widget w) => w is DsFieldInfoButton;

  /// The text the tap shows.
  String get message => widgetAs<DsFieldInfoButton>().message;

  /// Whether its tooltip is on screen now (a tooltip's overlay is built below
  /// it in the tree).
  bool get isShowing => inside(find.text(message)).evaluate().isNotEmpty;
}

/// `DsFieldActions`: several in-field buttons as one suffix of a field.
class DsFieldActionsHarness extends Harness {
  DsFieldActionsHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<DsFieldActionsHarness>(
    'кнопки поля',
    _isActions,
    DsFieldActionsHarness.new,
  );

  static bool _isActions(Widget w) => w is DsFieldActions;

  /// Its buttons, in order.
  List<DsFieldButtonHarness> get buttons => all(DsFieldButtonHarness.kind);
}
