// Drives the «Нова версія» dialog of a norm (`NormVersionDialog`).
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/settings/settings_page/norms_view/norm_version_dialog/norm_version_dialog.dart';

import '../../../../../harness_core/harness.dart';

class NormVersionDialogHarness extends AppDialogHarness {
  NormVersionDialogHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<NormVersionDialogHarness>(
    'нова версія норми',
    _isDialog,
    NormVersionDialogHarness.new,
  );

  static bool _isDialog(Widget w) => w is NormVersionDialog;

  FieldHarness get validFrom => field('validFrom');
  FieldHarness get validTo => field('validTo');
  FieldHarness get value => field('value');
  bool get hasValue => has(FieldHarness.kind) && fieldNames.contains('value');

  /// The form's field names, in order.
  List<String> get fieldNames => [for (final f in fields) f.name];

  /// «Вид підстави».
  DsDropdownHarness get status => field('status').dropdown;
  FieldHarness get act => field('act');
  FieldHarness get legalRef => field('legalRef');

  /// The rows of a list.
  DsFieldRowsHarness get rows => first(DsFieldRowsHarness.kind);

  /// «Додати рядок» of the rows.
  Future<void> addRow() => rows.addButton.tap();

  /// The cell [column] of the row [index] of a list.
  FieldHarness cell(int index, String column) => rows.row(index).field(column);

  /// The message under the rows of a list.
  String get rowsError =>
      byKey(WidgetHarness.kind, const Key('norm-rows-error')).text;

  /// «На цю дату є вбудована версія…».
  NoticeBannerHarness get overridesNotice =>
      byKey(NoticeBannerHarness.kind, const Key('norm-version-overrides'));

  /// «Ваша версія з … уже є — її буде замінено».
  NoticeBannerHarness get replacesNotice =>
      byKey(NoticeBannerHarness.kind, const Key('norm-version-replaces'));

  /// «Записати (Ctrl+Enter)».
  ButtonHarness get saveButton => button(const Key('norm-version-save'));

  Future<void> save() => saveButton.tap();
}
