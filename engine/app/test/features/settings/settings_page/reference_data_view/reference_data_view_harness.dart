// Drives «Адміністрування → Довідкові дані» (`ReferenceDataView`): the table of
// packs, the table of the database's sets, the warning when there is no pack,
// the actions «Оновити в цій базі», «Застосувати до всіх баз», «Завантажити
// пакет з файлу» and the question before an update.
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/settings/settings_page/reference_data_view/reference_data_view.dart';

import '../../../../harness_core/harness.dart';

class ReferenceDataViewHarness extends Harness {
  ReferenceDataViewHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<ReferenceDataViewHarness>(
    'довідкові дані',
    _isView,
    ReferenceDataViewHarness.new,
  );

  static bool _isView(Widget w) => w is ReferenceDataView;

  /// «Пакети» (absent without a pack).
  DenseTableHarness get packs => byKey(
    WidgetHarness.kind,
    const Key('reference-packs'),
  ).first(DenseTableHarness.kind);

  /// «Набори в цій базі».
  DenseTableHarness get sets => byKey(
    WidgetHarness.kind,
    const Key('reference-sets'),
  ).first(DenseTableHarness.kind);

  /// «Довідкові дані не завантажено…».
  NoticeBannerHarness get noPack =>
      byKey(NoticeBannerHarness.kind, const Key('reference-no-pack'));

  ButtonHarness get applyButton => button(const Key('action-applyReference'));
  ButtonHarness get applyAllButton =>
      button(const Key('action-applyReferenceAll'));
  ButtonHarness get uploadButton =>
      button(const Key('action-uploadReferencePack'));

  /// «Оновити довідкові дані в цій базі?».
  ConfirmDialogHarness get confirm => screen.byKey(
    ConfirmDialogHarness.kind,
    const Key('reference-apply-confirm'),
  );

  /// The last snack bar.
  SnackHarness get snack => screen.first(SnackHarness.kind);
}
