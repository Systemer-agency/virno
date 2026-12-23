// Harness of «Календар місцевих податків» (`LocalTaxCalendarPage`): the
// table of the obligations and the details of the selected one.
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/localtax/localtax_calendar_page/localtax_calendar_page.dart';

import '../../../harness_core/harness.dart';

class LocalTaxCalendarPageHarness extends Harness {
  LocalTaxCalendarPageHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<LocalTaxCalendarPageHarness>(
    'календар місцевих податків',
    _isPage,
    LocalTaxCalendarPageHarness.new,
  );

  static bool _isPage(Widget w) => w is LocalTaxCalendarPage;

  PageFrameHarness get page => first(PageFrameHarness.kind);

  DenseTableHarness get table =>
      byKey(DenseTableHarness.kind, const Key('localtax-calendar'));

  WidgetHarness get details =>
      byKey(WidgetHarness.kind, const Key('localtax-calendar-details'));

  /// The number of texts on the page that match [pattern]
  /// (`find.textContaining` with a pattern, so an amount matches regardless of
  /// its thousands separator).
  int countTextMatching(Pattern pattern) =>
      texts.where((t) => t.contains(pattern)).length;
}
