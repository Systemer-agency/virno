// Harness of «Штатний розпис» (`StaffingPage`): the positions with their
// state, the totals, the employees of the selected position and the
// commands of the title bar.
import 'package:flutter/rendering.dart' show RenderParagraph;
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/split_pane/split_pane.dart';
import 'package:oblik/features/hr/staffing_page/staffing_page.dart';

import '../../../harness_core/harness.dart';

class StaffingPageHarness extends Harness {
  StaffingPageHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<StaffingPageHarness>(
    'штатний розпис',
    _isPage,
    StaffingPageHarness.new,
  );

  static bool _isPage(Widget w) => w is StaffingPage;

  PageFrameHarness get page => first(PageFrameHarness.kind);

  DenseTableHarness get positions =>
      byKey(DenseTableHarness.kind, const Key('staffing-table'));

  /// The state pill of position [position] («Вакансія 0,5»).
  StatusPillHarness stateOf(String position) =>
      byKey(StatusPillHarness.kind, ValueKey('staffing-state-$position'));

  WidgetHarness get totals =>
      byKey(WidgetHarness.kind, const Key('staffing-totals'));

  /// Whether a total is cut («Штатн…»): a text of [totals] wider than its
  /// place.
  bool get totalsCut => descendantsOf(totals.element).any((e) {
    final box = e.renderObject;
    return box is RenderParagraph && box.didExceedMaxLines;
  });

  /// The employees of the position [position].
  DenseTableHarness employeesOf(String position) =>
      byKey(DenseTableHarness.kind, ValueKey('staffing-employees-$position'));

  /// Where the employees of [position] stand, in sight or not: in a low window
  /// they are below the positions until the page scrolls.
  Rect employeesRectOf(String position) => tester.getRect(
    find.byKey(ValueKey('staffing-employees-$position'), skipOffstage: false),
  );

  /// Brings the employees of [position] into sight: in a low window they stand
  /// below the positions, and the page scrolls to them.
  Future<void> showEmployeesOf(String position) async {
    await tester.ensureVisible(
      find.byKey(ValueKey('staffing-employees-$position'), skipOffstage: false),
    );
    await settle();
  }

  /// The single scroll of both tables in a low window (a phone in landscape),
  /// where there is no divider.
  WidgetHarness get flow =>
      byKey(WidgetHarness.kind, const Key('staffing-flow'));

  /// The divider between the positions and the employees.
  WidgetHarness get divider => first(
    HarnessKind<WidgetHarness>(
      'роздільник',
      (w) => w is SplitPane,
      WidgetHarness.new,
    ),
  );

  /// The commands of the title bar.
  ActionButtonsHarness get actions => first(ActionButtonsHarness.kind);

  /// «Прийняти на вакансію (Ins)».
  ButtonHarness get hireButton => actions.action('hr.hire');

  /// «Змінити розпис» / «Створити розпис».
  ButtonHarness get changeScheduleButton => actions.action('changeSchedule');
}
