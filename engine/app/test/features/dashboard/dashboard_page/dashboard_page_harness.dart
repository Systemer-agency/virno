// Drives «Робочий стіл» (`DashboardPage`): the cards by their keys (`dash-…`),
// the banners above them, the balance tiles with their lines, the tables of
// unposted documents and VAT deadlines, the favourite reports and the first-run
// view of a database with no organization.
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/features/dashboard/dashboard_page/dashboard_page.dart';

import '../../../harness_core/harness.dart';
import '../../bases/first_run_wizard/first_run_wizard_harness.dart';

class DashboardPageHarness extends Harness {
  DashboardPageHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<DashboardPageHarness>(
    'робочий стіл',
    _isPage,
    DashboardPageHarness.new,
  );

  static bool _isPage(Widget w) => w is DashboardPage;

  PageFrameHarness get page => first(PageFrameHarness.kind);

  // ---- cards ------------------------------------------------------------

  /// The card with [key] (`dash-org`, `dash-period`, …).
  TitledCardHarness card(String key) => byKey(TitledCardHarness.kind, Key(key));

  TitledCardHarness get orgCard => card('dash-org');
  TitledCardHarness get periodCard => card('dash-period');
  TitledCardHarness get closingCard => card('dash-closing');
  TitledCardHarness get unpostedCard => card('dash-unposted');
  TitledCardHarness get vatCard => card('dash-vat');
  TitledCardHarness get favouritesCard => card('dash-favourites');

  /// «Усі реквізити →» of the organization card.
  ButtonHarness get orgAllButton => button(const Key('dash-org-all'));

  /// «До закриття» of «Поточний період».
  ButtonHarness get periodClosingButton =>
      button(const Key('dash-period-closing'));

  // ---- working period -----------------------------------------------------

  /// «Нові документи датуються».
  KeyValueLineHarness get newDateLine =>
      byKey(KeyValueLineHarness.kind, const Key('dash-new-date'));

  /// «Поза робочим періодом»: the line (one link) or the pair of links.
  WidgetHarness get outsideDrafts =>
      byKey(WidgetHarness.kind, const Key('dash-outside-drafts'));
  WidgetHarness get outsideDraftsBefore =>
      byKey(WidgetHarness.kind, const Key('dash-outside-drafts-before'));
  WidgetHarness get outsideDraftsAfter =>
      byKey(WidgetHarness.kind, const Key('dash-outside-drafts-after'));

  // ---- banners ------------------------------------------------------------

  /// The warning about unbalanced opening balances (account 00).
  NoticeBannerHarness get openingImbalance =>
      byKey(NoticeBannerHarness.kind, const Key('dash-opening-imbalance'));
  ButtonHarness get openingImbalanceDocsButton =>
      button(const Key('dash-opening-imbalance-docs'));
  ButtonHarness get openingImbalanceTbButton =>
      button(const Key('dash-opening-imbalance-tb'));

  /// The one-time hint about a closed working period.
  NoticeBannerHarness get closedHint =>
      byKey(NoticeBannerHarness.kind, const Key('dash-closed-hint'));
  ButtonHarness get closedHintSwitchButton =>
      button(const Key('dash-closed-hint-switch'));
  ButtonHarness get closedHintDismissButton =>
      button(const Key('dash-closed-hint-dismiss'));

  // ---- what to do -----------------------------------------------------------

  /// «Що зробити»: the most urgent task and the rows under it.
  TitledCardHarness get tasksCard => card('dash-tasks');

  /// The most urgent task in one sentence, the headline of the desktop.
  WidgetHarness get tasksSentence =>
      byKey(WidgetHarness.kind, const Key('dash-tasks-sentence'));

  /// The check mark beside the sentence.
  bool get tasksChecked => tasksCard.all(checkMark).isNotEmpty;

  static const checkMark = HarnessKind<WidgetHarness>(
    'галочка',
    _isCheckMark,
    WidgetHarness.new,
  );

  static bool _isCheckMark(Widget w) => w is CheckMark;

  /// The row of the signal [code].
  WidgetHarness task(String code) =>
      tasksCard.byKey(WidgetHarness.kind, Key('dash-task-$code'));

  /// The codes of the rows, from the top down.
  List<String> get tasks => [
    for (final row in tasksCard.all(_taskRow))
      (row.element.widget.key! as ValueKey<String>).value.substring(
        _taskKey.length,
      ),
  ];

  static const _taskKey = 'dash-task-';

  static const _taskRow = HarnessKind<WidgetHarness>(
    'справа',
    _isTaskRow,
    WidgetHarness.new,
  );

  static bool _isTaskRow(Widget w) => switch (w.key) {
    ValueKey<String>(:final value) =>
      value.startsWith(_taskKey) && !value.startsWith('${_taskKey}open-'),
    _ => false,
  };

  /// The button of the row of the signal [code].
  ButtonHarness taskButton(String code) => button(Key('${_taskKey}open-$code'));

  /// «Показати всі» under the first rows.
  ButtonHarness get allTasksButton => button(const Key('dash-tasks-all'));

  /// «Не вдалося перевірити показників: 2» with «Повторити».
  WidgetHarness get tasksFailed =>
      byKey(WidgetHarness.kind, const Key('dash-tasks-failed'));
  ButtonHarness get tasksRetryButton => button(const Key('dash-tasks-retry'));

  // ---- closing ------------------------------------------------------------

  /// The month [period] (`2026-01`) in the closing card's strip.
  WidgetHarness closingMonth(String period) =>
      closingCard.byKey(WidgetHarness.kind, Key('month-$period'));

  // ---- balances -----------------------------------------------------------

  /// «Ключові залишки»: the title and the cards of money and debts under it.
  WidgetHarness get balancesCard =>
      byKey(WidgetHarness.kind, const Key('dash-balances'));

  /// The tile with [key] (`balance-money`, `-receivables`, `-payables`).
  BalanceTileHarness tile(String key) =>
      balancesCard.byKey(BalanceTileHarness.kind, Key(key));

  BalanceTileHarness get moneyTile => tile('balance-money');
  BalanceTileHarness get receivablesTile => tile('balance-receivables');
  BalanceTileHarness get payablesTile => tile('balance-payables');

  // ---- documents and VAT --------------------------------------------------

  DenseTableHarness get unpostedTable =>
      byKey(DenseTableHarness.kind, const Key('unposted-table'));
  DenseTableHarness get vatTable =>
      byKey(DenseTableHarness.kind, const Key('vat-table'));

  /// «Усі (N) →» under the unposted documents.
  ButtonHarness get unpostedAllButton => button(const Key('dash-unposted-all'));

  /// «Журнал документів» on the unposted documents card
  /// (`action:dash-unposted-journal`).
  ButtonHarness get unpostedJournalButton =>
      button(const Key('dash-unposted-journal'));

  /// The error panel of the unposted documents, with «Повторити».
  ErrorPanelHarness get unpostedError =>
      unpostedCard.first(ErrorPanelHarness.kind);

  /// The error panel of the key balances, with «Повторити».
  ErrorPanelHarness get balancesError =>
      balancesCard.first(ErrorPanelHarness.kind);

  // ---- favourites ---------------------------------------------------------

  /// The chip of the favourite report [code].
  WidgetHarness favourite(String code) =>
      byKey(WidgetHarness.kind, Key('fav-report-$code'));

  // ---- first run ------------------------------------------------------------

  /// The first start in a database without an organization.
  FirstRunWizardHarness get firstRun => first(FirstRunWizardHarness.kind);

  /// «Оновити» by its key, Ctrl+Shift+F5.
  Future<void> refreshByKey() => keys.ctrlShift(LogicalKeyboardKey.f5);
}

/// A tile of the key balances: the title, the amount (a drill-down when it
/// is a link) and the lines under it.
class BalanceTileHarness extends Harness {
  BalanceTileHarness(super.tester, super.root, super.description);

  /// Any widget: a tile is a private widget found by its key.
  static const kind = HarnessKind<BalanceTileHarness>(
    'плитка залишку',
    _any,
    BalanceTileHarness.new,
  );

  static bool _any(Widget _) => true;

  /// The amount in hryvnias (`balance-amount`).
  WidgetHarness get amount =>
      byKey(WidgetHarness.kind, const Key('balance-amount'));

  static const _line = HarnessKind<WidgetHarness>(
    'рядок плитки',
    _isLine,
    WidgetHarness.new,
  );

  static bool _isLine(Widget w) => w is InkWell;

  /// The line [label] («Каса (30)»), a row without an individual key.
  WidgetHarness line(String label) =>
      where(_line, (l) => l.texts.contains(label), what: '«$label»');
}
