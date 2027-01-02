// Tab moves through the fields of a form top to bottom, left to right. The
// buttons of the title bar have their own shortcuts (Ctrl+S, Ctrl+Enter,
// Ctrl+P, Ctrl+Shift+D), so from «←» Tab goes to the first field, «Номер», not
// to «Записати».
import 'dart:async';
import 'dart:ui';

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/models/meta.dart';
import 'package:oblik/shell/routes.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

FakeRpc _rpc() => standardRpc()
  ..onValue('ui.prefs.get', const <String, Object?>{})
  ..on('ui.prefs.set', (_) => null)
  ..on(
    'choice.links.calculate',
    (_) => {'changes': <Object?>[], 'notices': <Object?>[]},
  )
  ..onValue('doc.get', invoiceJson())
  ..on(
    'catalog.get',
    (p) => counterparties.firstWhere((c) => c['id'] == p['id']),
  );

/// Puts the focus on the «←» button of the title bar.
Future<void> _focusBack(TestApp app) async {
  expect(app.screen, showsTooltip('Назад (Esc)'));
  await app.screen.buttonWithTooltip('Назад (Esc)').focus();
  expect(app.screen.focusedTooltip, 'Назад (Esc)');
}

void main() {
  testWidgets('document: Tab from «←» goes to «Номер», then «Дата», '
      'Shift+Tab back', (tester) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: AppRoutes.document(invoiceId),
    );
    await _focusBack(app);

    // «Номер» is a field of the form like the others (a standard field of the
    // model), and the first one.
    await app.screen.keys.tab();
    expect(app.screen.focusedFieldName, 'number');
    await app.screen.keys.tab();
    expect(app.screen.focusedFieldName, 'date');
    expect(app.screen.focusedFieldKind, FieldKind.date);

    await app.screen.keys.shiftTab();
    await app.screen.keys.shiftTab();
    expect(app.screen.focusedTooltip, 'Назад (Esc)');
  });

  testWidgets('catalog card: Tab from «←» goes to the first field', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: AppRoutes.catalog('counterparty'),
    );
    unawaited(app.router.push(AppRoutes.catalogItem('counterparty', alphaId)));
    await tester.pumpAndSettle();
    expect(app.catalogItem, isShown);
    await _focusBack(app);

    await app.screen.keys.tab();
    expect(app.screen.focusedFieldName, isNotNull);
  });

  /// A type with no table parts (like «Лікарняний») whose header of 24 fields
  /// is taller than its pane at 1280×700.
  final tall = <String, Object?>{
    'code': 'cash.bank_receipt',
    'label': 'Надходження на банківський рахунок',
    'labelPlural': 'Надходження на банківський рахунок',
    'module': 'cash',
    'fields': [
      for (var i = 0; i < 24; i++)
        {
          'name': 'f$i',
          'label': 'Поле $i',
          'kind': 'STRING',
          if (i > 8) 'facet': 'Група',
        },
    ],
    'tables': <Object?>[],
    'postable': true,
  };

  Future<TestApp> openTall(
    WidgetTester tester, {
    required String status,
    bool readOnly = false,
  }) async {
    final doc = invoiceJson(status: status);
    if (readOnly) {
      doc['fieldStates'] = {
        '': {'readOnly': true, 'hint': 'Період закрито до 31.03.2026'},
      };
      // The read view shows «Коментар» only when there is one.
      doc['comment'] = 'Оплата за договором';
    }
    doc['type'] = 'cash.bank_receipt';
    doc['header'] = {for (var i = 0; i < 24; i++) 'f$i': 'v$i'};
    doc['tables'] = <String, Object?>{};
    final rpc = _rpc()
      ..onValue('meta.documentTypes', [salesInvoiceMeta, tall])
      ..onValue('doc.get', doc);
    final app = await pumpApp(
      tester,
      rpc,
      location: AppRoutes.document(invoiceId),
    );
    tester.view.physicalSize = const Size(1280, 700);
    await tester.pumpAndSettle();
    return app;
  }

  testWidgets('a saved document without table parts, its header taller than '
      'the pane (1280×700): Tab from «←» goes into the fields, not to '
      '«Провести» of the postings panel (keyboard-faults §3)', (tester) async {
    final app = await openTall(tester, status: 'DRAFT');
    await _focusBack(app);
    await app.screen.keys.tab();
    expect(app.screen.focusedFieldName, 'number');
    await app.screen.keys.tab();
    expect(app.screen.focusedFieldName, 'date');
    await app.screen.keys.tab();
    expect(app.screen.focusedFieldName, 'f0');
  });

  for (final (name, status, readOnly) in [
    ('a posted document (it stays editable)', 'POSTED', false),
    ('a document of a closed period (read-only)', 'POSTED', true),
  ]) {
    testWidgets('$name: Tab goes through the fields, then «Коментар», then '
        'the postings panel', (tester) async {
      final app = await openTall(tester, status: status, readOnly: readOnly);
      await _focusBack(app);
      final visited = <String?>[];
      for (var i = 0; i < 28; i++) {
        await app.screen.keys.tab();
        visited.add(app.screen.focusedFieldName);
      }
      expect(visited.take(3), ['number', 'date', 'f0']);
      expect(visited[25], 'f23');
      expect(visited[26], 'comment');
      expect(visited[27], isNull, reason: 'the postings panel');
    });
  }
}
