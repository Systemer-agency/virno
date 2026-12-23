// Tests that a document's name and its number with the date can be copied on
// their own: «⋮» of the form has «Копіювати назву» and «Копіювати номер і
// дату», and the title menu has the same; the « *» of unsaved changes is never
// copied.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

FakeRpc _rpc() => standardRpc()..onValue('doc.get', invoiceJson());

void main() {
  testWidgets('«⋮»: the name without « *» of unsaved changes, the number '
      'with the date as the subtitle shows them', (tester) async {
    final clipboard = ClipboardCapture(tester);
    final app = await pumpApp(
      tester,
      _rpc(),
      location: '/documents/$invoiceId',
    );
    final form = app.documentForm;
    // An unsaved change puts the mark in the title.
    await form.field('comment').focus();
    await form.field('comment').typeText('Терміново');
    await form.keys.tab();
    expect(form.isDirty, isTrue);
    expect(form.title, 'Реалізація товарів і послуг *');

    final menu = await form.openMore();
    expect(menu.item(const Key('doc-copy-title')).label, 'Копіювати назву');
    expect(
      menu.item(const Key('doc-copy-number')).label,
      'Копіювати номер і дату',
    );
    await menu.choose(const Key('doc-copy-title'));
    expect(clipboard.copied.last, 'Реалізація товарів і послуг');
    expect(
      app.screen.snack.message,
      'Скопійовано: Реалізація товарів і послуг',
    );
    await form.copyNumberAndDate();
    expect(clipboard.copied.last, 'РН-000012 від 15.03.2026');
    // And «⋮» → «Копіювати назву» in one go.
    await form.copyTitle();
    expect(clipboard.copied.last, 'Реалізація товарів і послуг');
  });

  testWidgets('the right button on the number names its entry as «⋮» does', (
    tester,
  ) async {
    final clipboard = ClipboardCapture(tester);
    final app = await pumpApp(
      tester,
      _rpc(),
      location: '/documents/$invoiceId',
    );
    final menu = await app.documentForm.page.rightClickSubtitle();
    expect(menu.labels, ['Копіювати назву', 'Копіювати номер і дату']);
    await menu.choose(const Key('copy-subtitle'));
    expect(clipboard.copied.single, 'РН-000012 від 15.03.2026');
  });

  testWidgets('a new document has no number yet: its entry says why', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      standardRpc()..onValue('doc.new', invoiceJson(id: null)),
      location: '/documents/new/trade.sales_invoice',
    );
    final menu = await app.documentForm.openMore();
    final entry = menu.item(const Key('doc-copy-number'));
    expect(entry.isEnabled, isFalse);
    // In a desktop menu, the reason is the tooltip of the entry's label.
    expect(
      entry.hasTooltip('Внутрішній № присвоїть програма під час запису'),
      isTrue,
    );
    expect(menu.item(const Key('doc-copy-title')).isEnabled, isTrue);
  });

  testWidgets('a new document: the menu of its title does not offer to copy '
      '«(новий) від …»', (tester) async {
    final app = await pumpApp(
      tester,
      standardRpc()..onValue('doc.new', invoiceJson(id: null)),
      location: '/documents/new/trade.sales_invoice',
    );
    final menu = await app.documentForm.page.rightClickTitle();
    expect(menu.labels, ['Копіювати назву']);
  });
}
