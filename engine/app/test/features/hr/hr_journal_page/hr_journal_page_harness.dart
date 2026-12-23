// Harness of «Кадровий журнал» (`HrJournalPage`): the period, the search,
// the kind filters and the table of the events.
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/hr/hr_journal_page/hr_journal_page.dart';

import '../../../harness_core/harness.dart';

class HrJournalPageHarness extends Harness {
  HrJournalPageHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<HrJournalPageHarness>(
    'кадровий журнал',
    _isPage,
    HrJournalPageHarness.new,
  );

  static bool _isPage(Widget w) => w is HrJournalPage;

  PageFrameHarness get page => first(PageFrameHarness.kind);

  FieldHarness get from => field('from');
  FieldHarness get to => field('to');

  DsSearchFieldHarness get searchField =>
      byKey(DsSearchFieldHarness.kind, const Key('hr-journal-search'));

  /// The chip for document type [docType].
  WidgetHarness typeChip(String docType) =>
      byKey(WidgetHarness.kind, ValueKey('hr-journal-type-$docType'));

  DenseTableHarness get table =>
      byKey(DenseTableHarness.kind, const Key('hr-journal-table'));
}
