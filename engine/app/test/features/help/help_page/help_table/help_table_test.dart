import 'package:flutter_test/flutter_test.dart';

import '../../../../harness_core/harness.dart';
import '../../../../support/fake_help.dart';
import '../../../../support/fixtures.dart';
import '../../../../support/test_app.dart';
import '../help_page_harness.dart';

// «Копіювати таблицю», shown over a table under the mouse, copies the table to
// the clipboard as tab-separated text, the heading row first, so it pastes into
// a spreadsheet cell by cell.

const _about =
    '---\nid: about\ntitle: Про тестову версію\norder: 0\n---\n\n'
    '## Що це\n\nТекст перед таблицею.\n\n'
    '| Документ | Рахунки |\n|---|---|\n'
    '| [Накладна](03-sales.md) | Дт **361** Кт 702 |\n'
    '| Акт | Дт 361 Кт 703 |\n\n'
    'Текст після таблиці.\n\n| Друга | таблиця |\n|---|---|\n| 1 | 2 |\n';

void main() {
  testWidgets('the mouse over a table shows «Копіювати таблицю»; it copies '
      'the table as rows of cells separated by tabs, without the marks of '
      'Markdown', (tester) async {
    final clipboard = ClipboardCapture(tester);
    final app = await pumpApp(
      tester,
      standardRpc(),
      location: '/help/about',
      help: FakeHelpSource({'about': _about}),
    );
    final help = app.harness(HelpPageHarness.kind);
    // The text between the tables stays text, so there are two tables, each on
    // its own.
    expect(help.tables, hasLength(2));
    final table = help.tables.first;
    expect(table.copyButton.exists, isFalse);
    await table.copyWithMouse();
    expect(
      clipboard.copied.last,
      'Документ\tРахунки\nНакладна\tДт 361 Кт 702\nАкт\tДт 361 Кт 703',
    );
    expect(app.screen, showsText('Скопійовано таблицю'));
    // The text around the tables is drawn normally.
    expect(help, showsText('Текст після таблиці.'));
  });

  testWidgets('on a touch screen a touch of the table shows the button', (
    tester,
  ) async {
    final clipboard = ClipboardCapture(tester);
    final app = await pumpApp(
      tester,
      standardRpc(),
      location: '/help/about',
      help: FakeHelpSource({'about': _about}),
      window: WindowSize.phone,
    );
    final help = app.harness(HelpPageHarness.kind);
    final table = help.tables.last;
    await table.ensureVisible();
    await table.touch();
    expect(table.copyButton.exists, isTrue);
    await table.copyButton.touch();
    expect(clipboard.copied.last, 'Друга\tтаблиця\n1\t2');
  });
}
