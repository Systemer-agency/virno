// Harness of «Графік відпусток» (`VacationSchedulePage`): the table of the
// planned vacations with their state and year strip, the commands.
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/hr/vacation_schedule_page/vacation_schedule_page.dart';
import 'package:oblik/features/hr/year_strip.dart';

import '../../../harness_core/harness.dart';

class VacationSchedulePageHarness extends Harness {
  VacationSchedulePageHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<VacationSchedulePageHarness>(
    'графік відпусток',
    _isPage,
    VacationSchedulePageHarness.new,
  );

  static bool _isPage(Widget w) => w is VacationSchedulePage;

  PageFrameHarness get page => first(PageFrameHarness.kind);

  /// «Рік» of the toolbar.
  FieldHarness get yearField => field('year');

  DenseTableHarness get table =>
      byKey(DenseTableHarness.kind, const Key('vacation-plan-table'));

  /// The state pill labelled [label] («перенесено»).
  StatusPillHarness pill(String label) =>
      where(StatusPillHarness.kind, (p) => p.label == label, what: '«$label»');

  /// The year strip of [employee]'s vacation planned from [start].
  YearStripHarness strip(String employee, String start) =>
      byKey(YearStripHarness.kind, ValueKey('vacation-strip-$employee-$start'));

  /// The commands of the title bar: «Створити графік», «Відкрити графік»,
  /// «Оформити відпустку».
  ActionButtonsHarness get actions =>
      byKey(ActionButtonsHarness.kind, const Key('vacation-plan-actions'));

  /// «Друк графіка», «Друк повідомлень».
  ActionButtonsHarness get prints =>
      byKey(ActionButtonsHarness.kind, const Key('vacation-plan-prints'));

  /// Why the rows show only the plan: the rejection of the schedule progress
  /// report.
  NoticeBannerHarness get progressError => byKey(
    NoticeBannerHarness.kind,
    const Key('vacation-plan-progress-error'),
  );

  /// «Створити графік».
  ButtonHarness get createButton => actions.action('create');

  /// «Оформити відпустку (Ins)» by the selected row.
  ButtonHarness get vacationButton => actions.action('vacation');
}

/// `YearStrip`: the spans of a year (planned and actual).
class YearStripHarness extends Harness {
  YearStripHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<YearStripHarness>(
    'смуга року',
    _isStrip,
    YearStripHarness.new,
  );

  static bool _isStrip(Widget w) => w is YearStrip;

  List<YearSpan> get spans => widgetAs<YearStrip>().spans;
}
