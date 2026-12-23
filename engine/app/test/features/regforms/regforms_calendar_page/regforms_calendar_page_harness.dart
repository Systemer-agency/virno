// Harness of «Календар звітності» (`RegformsCalendarPage`): the table of the
// reports and taxes, the details of the selected line, the count of the
// overdue and the actions «Позначити поданим», «Не подаємо цю форму».
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/regforms/regforms_calendar_page/regforms_calendar_page.dart';

import '../../../harness_core/harness.dart';

class RegformsCalendarPageHarness extends Harness {
  RegformsCalendarPageHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<RegformsCalendarPageHarness>(
    'календар звітності',
    _isPage,
    RegformsCalendarPageHarness.new,
  );

  static bool _isPage(Widget w) => w is RegformsCalendarPage;

  PageFrameHarness get page => first(PageFrameHarness.kind);

  DenseTableHarness get table =>
      byKey(DenseTableHarness.kind, const Key('regforms-calendar'));

  WidgetHarness get details =>
      byKey(WidgetHarness.kind, const Key('regforms-calendar-details'));

  WidgetHarness get overdue =>
      byKey(WidgetHarness.kind, const Key('calendar-overdue'));

  /// «Позначити поданим» / «Зняти позначку «подано»» (Ctrl+Enter).
  ButtonHarness get filedButton => button(const Key('action-calendar-filed'));

  /// «Не подаємо цю форму» / «Подаємо цю форму».
  ButtonHarness get formOffButton =>
      button(const Key('action-calendar-form-off'));
}
