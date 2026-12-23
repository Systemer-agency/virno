// Harness of `base_dialogs.dart`: confirmation by database name
// (`ConfirmByNameDialog`), the database name dialog (`showBaseNameDialog`) and
// the demo template chooser (`DemoTemplatePicker`).
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/features/bases/base_dialogs/base_dialogs.dart';
import 'package:oblik/features/bases/bases_api.dart';

import '../../../core/ui/ds/dialogs/confirm_phrase/confirm_phrase_harness.dart';
import '../../../harness_core/harness.dart';

/// `ConfirmByNameDialog` and the reset dialog, where typing the database name
/// enables the dangerous action.
class ConfirmByNameDialogHarness extends AppDialogHarness {
  ConfirmByNameDialogHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<ConfirmByNameDialogHarness>(
    'підтвердження назвою бази',
    _isDialog,
    ConfirmByNameDialogHarness.new,
  );

  static bool _isDialog(Widget w) => w is AppDialog;

  /// The typed name: the field `confirmName` of `ConfirmByNameDialog` and of
  /// the reset dialog of the settings (`ResetBaseDialog`), which the database
  /// list of the login screen opens too.
  DecoratedField get nameField => field('confirmName');

  ButtonHarness get actionButton => button(const Key('confirm-action'));

  /// The name to retype: its sample and «Копіювати».
  DsConfirmPhraseHarness get phrase => single(DsConfirmPhraseHarness.kind);

  /// Types the name (each change re-checks it: one frame, like a keystroke).
  Future<void> typeName(String name) => nameField.enterText(name);

  Future<void> run() => actionButton.tap();
}

/// The database name dialog (rename, copy, the wizard's new database).
class BaseNameDialogHarness extends AppDialogHarness {
  BaseNameDialogHarness(super.tester, super.root, super.description);

  FieldHarness get name => field('name');

  ButtonHarness get okButton => button(const Key('base-name-save'));

  Future<void> ok() => okButton.tap();
}

/// `DemoDataOptions`: «Обсяг даних», the year and what the database will hold.
class DemoDataOptionsHarness extends Harness {
  DemoDataOptionsHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<DemoDataOptionsHarness>(
    'обсяг демо-даних',
    _isOptions,
    DemoDataOptionsHarness.new,
  );

  static bool _isOptions(Widget w) => w is DemoDataOptions;

  /// «Рік демо-даних».
  DsDropdownHarness get year =>
      byKey(DsDropdownHarness.kind, const Key('demo-year'));

  /// «Обсяг даних»: «Повний …» or «Короткий приклад».
  DsRadioGroupHarness get volume =>
      byKey(DsRadioGroupHarness.kind, const Key('demo-volume'));

  Future<void> chooseVolume(DemoVolume v) => volume.choose(v);

  /// What a full database will hold and how it is made.
  WidgetHarness get volumeLabel =>
      byKey(WidgetHarness.kind, const Key('demo-volume-label'));
}

/// `DemoTemplatePicker`: the template tiles over the options of the data.
class DemoTemplatePickerHarness extends DemoDataOptionsHarness {
  DemoTemplatePickerHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<DemoTemplatePickerHarness>(
    'вибір демо-підприємства',
    _isPicker,
    DemoTemplatePickerHarness.new,
  );

  static bool _isPicker(Widget w) => w is DemoTemplatePicker;

  /// The tile of the template [code] (`demo-template-<code>`).
  WidgetHarness tile(String code) =>
      byKey(WidgetHarness.kind, Key('demo-template-$code'));

  Future<void> choose(String code) => tile(code).tap();

  /// Why no template can be chosen, when the reason is one for all of them.
  NoticeBannerHarness get refusal =>
      byKey(NoticeBannerHarness.kind, const Key('demo-templates-refusal'));

  /// The code of the currently chosen template (`null` if none).
  String? get chosen => widgetAs<DemoTemplatePicker>().template;
}

/// The dialogs of `base_dialogs.dart` on the screen.
extension BaseDialogs on Harness {
  BaseNameDialogHarness get baseNameDialog => byKey(
    const HarnessKind<BaseNameDialogHarness>(
      'назва бази',
      _isAppDialog,
      BaseNameDialogHarness.new,
    ),
    const Key('base-name-dialog'),
  );

  /// The top-most dialog asking for the database name (delete, reset, restore).
  ConfirmByNameDialogHarness get confirmByNameDialog =>
      last(ConfirmByNameDialogHarness.kind);
}

bool _isAppDialog(Widget w) => w is AppDialog;
