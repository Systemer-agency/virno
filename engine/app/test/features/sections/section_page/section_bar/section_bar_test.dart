// The row «Усе в розділі» under the title of a section with journals: the list
// of the section stays behind its button, and the starred reports are one click
// away beside it.
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import '../../../../harness_core/harness.dart';
import '../../../../support/fixtures.dart';
import '../../../../support/test_app.dart';
import '../section_page_harness.dart';

Future<(TestApp, SectionPageHarness)> _open(WidgetTester tester) async {
  final rpc = standardRpc()..on('doc.list', (p) => page(const []));
  final app = await pumpApp(tester, rpc, location: '/section/sales');
  return (app, app.harness(SectionPageHarness.kind));
}

void main() {
  testWidgets('closed until asked; the button, Esc and a tap beside close it', (
    tester,
  ) async {
    final (app, section) = await _open(tester);
    final bar = section.bar;
    expect(bar.isOpen, isFalse);
    expect(section.index.exists, isFalse);

    await bar.toggle.tap();
    expect(bar.isOpen, isTrue);
    expect(section.index.exists, isTrue);
    expect(section.index.hasFocus, isTrue);
    await bar.toggle.tap();
    expect(section.index.exists, isFalse);

    await bar.toggle.tap();
    await app.screen.keys.escape();
    expect(bar.isOpen, isFalse);
    expect(bar.toggle.hasFocus, isTrue);
    expect(app.location, '/section/sales');

    await bar.toggle.tap();
    await bar.tapBeside();
    expect(bar.isOpen, isFalse);
  });

  testWidgets('a starred report stands in the row and opens from there; '
      'without one a line says how to get it', (tester) async {
    final (app, section) = await _open(tester);
    final bar = section.bar;
    expect(bar.hint.text, 'Позначте звіт зірочкою — він з’явиться тут.');

    final index = await section.openIndex();
    final code = index.itemKeys
        .firstWhere((k) => k.startsWith('section-item-report-'))
        .substring('section-item-report-'.length);
    await index.star(code).tap();
    expect(bar.isOpen, isTrue);
    expect(bar.favourite(code).exists, isTrue);
    expect(bar.hint.exists, isFalse);

    await bar.toggle.tap();
    await bar.favourite(code).tap();
    expect(app.location, startsWith('/reports/$code'));
  });

  testWidgets(
    'choosing an entry closes the list; «←» comes back to it closed',
    (tester) async {
      final (app, section) = await _open(tester);
      final index = await section.openIndex();
      await index.item('catalog', 'counterparty').tap();
      expect(app.location, '/catalogs/counterparty');
      app.router.pop();
      await app.screen.settle();
      expect(app.location, '/section/sales');
      expect(section.bar.isOpen, isFalse);
    },
  );

  testWidgets('another section chosen in the side menu starts closed', (
    tester,
  ) async {
    final (app, section) = await _open(tester);
    await section.openIndex();
    await app.shell.openSection('inventory');
    final next = app.harness(SectionPageHarness.kind);
    expect(app.location, '/section/inventory');
    expect(next.bar.isOpen, isFalse);
    expect(next.index.exists, isFalse);
  });

  testWidgets('the search closes the list', (tester) async {
    final (app, section) = await _open(tester);
    await section.openIndex();
    await app.screen.keys.ctrl(LogicalKeyboardKey.keyF);
    expect(app.shell.palette, isShown);
    await app.shell.palette.close();
    expect(section.bar.isOpen, isFalse);
  });
}
