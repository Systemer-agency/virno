// Harnesses of the single-tax payer: the panel (`FopPage`) and its card on
// «Головна» (`FopDashboardCard`).
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/fop/fop_dashboard_card.dart';
import 'package:oblik/features/fop/fop_page/fop_page.dart';

import '../../../harness_core/harness.dart';

/// How many texts under a harness match [pattern] (`find.textContaining`
/// with a `RegExp`: a group separator is a non-breaking space).
extension PatternTexts on Harness {
  int countTextMatching(Pattern pattern) =>
      inside(find.textContaining(pattern)).evaluate().length;
}

class FopPageHarness extends Harness {
  FopPageHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<FopPageHarness>(
    'панель ФОП',
    _isPage,
    FopPageHarness.new,
  );

  static bool _isPage(Widget w) => w is FopPage;

  /// The page title: «Панель ФОП», «Панель платника єдиного податку» of a legal
  /// entity.
  String get title => first(PageFrameHarness.kind).title;

  TitledCardHarness get statusCard =>
      byKey(TitledCardHarness.kind, const Key('fop-status'));
  TitledCardHarness get limitCard =>
      byKey(TitledCardHarness.kind, const Key('fop-limit'));

  /// «Найближчі платежі й звіти».
  TitledCardHarness get nextCard =>
      byKey(TitledCardHarness.kind, const Key('fop-next'));

  WidgetHarness get calendar =>
      byKey(WidgetHarness.kind, const Key('fop-calendar'));

  /// The rows of the calendar: a table, or cards on a phone.
  DenseTableHarness get calendarTable =>
      byKey(DenseTableHarness.kind, const Key('fop-calendar'));

  /// Scrolls the panel down to the calendar (its list builds what is in
  /// view) and returns it.
  Future<DenseTableHarness> scrollToCalendar() async {
    final calendar = find.descendant(
      of: root,
      matching: find.byKey(const Key('fop-calendar')),
    );
    if (calendar.evaluate().isEmpty) {
      await tester.scrollUntilVisible(
        calendar,
        200,
        maxScrolls: 50,
        scrollable: inside(find.byType(Scrollable)).first,
      );
    }
    await tester.ensureVisible(calendar);
    await settle();
    return calendarTable;
  }

  WidgetHarness get limitText =>
      byKey(WidgetHarness.kind, const Key('fop-limit-text'));

  WidgetHarness get limitExceeded =>
      byKey(WidgetHarness.kind, const Key('fop-limit-exceeded'));

  /// What the limit does not count: the income through digital platforms.
  WidgetHarness get limitPlatformNote =>
      byKey(WidgetHarness.kind, const Key('fop-limit-platform-note'));

  /// The quick link «Податкова відпустка».
  ButtonHarness get holidayLink =>
      byKey(ButtonHarness.kind, const Key('fop-link-holiday'));

  /// The quick link «Книга обліку доходів».
  ButtonHarness get incomeBookLink =>
      byKey(ButtonHarness.kind, const Key('fop-link-income-book'));

  /// The quick link «Запис книги доходів вручну» (a new document).
  ButtonHarness get incomeEntryLink =>
      byKey(ButtonHarness.kind, const Key('fop-link-income-entry'));

  /// «Ввести статус» / «Змінити статус» on the status card.
  ButtonHarness get newStatusButton =>
      byKey(ButtonHarness.kind, const Key('fop-status-new'));
}

class FopDashboardCardHarness extends Harness {
  FopDashboardCardHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<FopDashboardCardHarness>(
    'картка «Єдиний податок»',
    _isCard,
    FopDashboardCardHarness.new,
  );

  static bool _isCard(Widget w) => w is FopDashboardCard;

  /// The card itself (`dashboard-fop`).
  TitledCardHarness get card =>
      byKey(TitledCardHarness.kind, const Key('dashboard-fop'));

  WidgetHarness get limit =>
      byKey(WidgetHarness.kind, const Key('dashboard-fop-limit'));

  /// The button that opens the panel.
  ButtonHarness get openPanel =>
      byKey(ButtonHarness.kind, const Key('dashboard-fop-open'));
}

/// An entry of a section page (`section-item-<kind>-<code>`).
WidgetHarness sectionItem(Harness screen, String kind, String code) =>
    screen.byKey(WidgetHarness.kind, Key('section-item-$kind-$code'));
