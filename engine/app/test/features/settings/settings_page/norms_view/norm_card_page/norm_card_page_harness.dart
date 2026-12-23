// Drives the card of a norm (`NormCardPage`, a page of the shell): the title
// and facts of the norm, «На дату» with the line «звідки значення», the version
// history, the rows of a list and «Журнал»; «←» goes back to the list.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/settings/settings_page/norms_view/norm_card_page/norm_card_page.dart';

import '../../../../../harness_core/harness.dart';
import '../norm_closed_months_dialog/norm_closed_months_dialog_harness.dart';
import '../norm_compare_dialog/norm_compare_dialog_harness.dart';
import '../norm_version_dialog/norm_version_dialog_harness.dart';

class NormCardPageHarness extends Harness {
  NormCardPageHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<NormCardPageHarness>(
    'картка норми',
    _isCard,
    NormCardPageHarness.new,
  );

  static bool _isCard(Widget w) => w is NormCardPage;

  PageFrameHarness get page => first(PageFrameHarness.kind);

  /// The norm's name (the page title).
  String get title => page.title;

  /// «←» «Назад» of the page: the list of the norms.
  ToolbarIconButtonHarness get backButton => page.backButton;

  /// The subtitle, «Код: … · Ділянка: … · Читають розрахунки: …».
  String get facts => page.subtitle ?? '';

  /// «Такої норми в програмі немає» of a code the server does not know.
  bool get isMissing =>
      keyed(const Key('norm-card-missing')).evaluate().isNotEmpty;

  /// «На дату» of the card.
  FieldHarness get onDate => field('asOf');

  /// The line «звідки значення» of «На дату».
  String get source =>
      byKey(WidgetHarness.kind, const Key('norm-card-source')).text;

  ListBuilderHarness get history => first(ListBuilderHarness.kind);

  DenseTableHarness get table => history.table;

  /// The version from [validFrom] (`dd.MM.yyyy`) of the layer [layer]
  /// («Вбудована», «Ваша»).
  DenseRowHarness version(String validFrom, {String? layer}) {
    for (var i = 0; i < table.rowCount; i++) {
      final r = table.row(i);
      final cells = r.cellTexts;
      if (cells.contains(validFrom) &&
          (layer == null || cells.contains(layer))) {
        return r;
      }
    }
    return table.rowWithText(validFrom);
  }

  /// «Стан» of a version: its text and tooltip.
  GridCellHarness state(String validFrom, {String? layer}) =>
      version(validFrom, layer: layer).cell('Стан');

  /// The badge of «Стан» (absent for a neutral state).
  StatusBadgeHarness stateBadge(String validFrom, {String? layer}) =>
      state(validFrom, layer: layer).first(StatusBadgeHarness.kind);

  /// The buttons of the history.
  ActionButtonsHarness get actions => history.actions;

  /// The rows table of the redaction in force (a list).
  DenseTableHarness get rows =>
      byKey(DenseTableHarness.kind, const Key('norm-card-rows'));

  String get rowsTitle =>
      byKey(WidgetHarness.kind, const Key('norm-card-rows-title')).text;

  /// «Журнал»: the tab and its table.
  Future<DenseTableHarness> openJournal() async {
    await byKey(WidgetHarness.kind, const Key('norm-card-tab-journal')).tap();
    return byKey(DenseTableHarness.kind, const Key('norm-card-journal'));
  }

  /// Opens the dialog of a new version. Without [from], Ins starts an empty
  /// one; with [from], that version is selected and F2 starts from it.
  Future<NormVersionDialogHarness> newVersion({String? from}) async {
    if (from != null) {
      await version(from).select();
      await keys.edit();
    } else {
      await keys.insertRow();
    }
    return screen.first(NormVersionDialogHarness.kind);
  }

  /// Del on the version [validFrom] of the accountant: the question.
  Future<NormClosedMonthsDialogHarness> withdraw(String validFrom) async {
    await version(validFrom, layer: 'Ваша').select();
    await keys.deleteRow();
    return screen.first(NormClosedMonthsDialogHarness.kind);
  }

  /// «Прийняти вбудовану» on the built-in version [validFrom].
  Future<NormClosedMonthsDialogHarness> acceptBuiltin(String validFrom) async {
    await version(validFrom, layer: 'Вбудована').select();
    await actions.action('acceptBuiltin').tap();
    return screen.first(NormClosedMonthsDialogHarness.kind);
  }

  /// «Порівняти з попередньою» on the redaction [validFrom].
  Future<NormCompareDialogHarness> compare(String validFrom) async {
    await version(validFrom).select();
    await actions.action('compare').tap();
    return screen.first(NormCompareDialogHarness.kind);
  }
}
