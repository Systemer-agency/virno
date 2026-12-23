// Tests the journal on a phone and the switch of its row layout. On a phone the
// filters are folded under «Відбір», because they would take five lines there.
// «Таблиця / Картки» is the button of the table itself (the corner of its
// header, or the end of the bar over the cards) on every width, the desktop
// included, and the choice is kept on the device. The rows are of a type that
// belongs to no real module: the journal knows no type by its code.
import 'package:flutter/widgets.dart' show Size;
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

final _rows = [
  {
    'id': invoiceId,
    'type': 'test_module.service_act',
    'typeLabel': 'Акт наданих послуг (тестовий модуль)',
    'number': 'АКТ-000001',
    'date': '2026-03-15',
    'status': 'POSTED',
    'deletionMark': false,
    'total': '1440.00',
    r'counterparty$': 'ТОВ «Альфа»',
  },
  {
    'id': paymentId,
    'type': 'test_module.service_act',
    'typeLabel': 'Акт наданих послуг (тестовий модуль)',
    'number': 'АКТ-000002',
    'date': '2026-03-20',
    'status': 'DRAFT',
    'deletionMark': false,
    'total': '980.00',
    r'counterparty$': 'ТОВ «Бета»',
  },
];

FakeRpc _rpc() => standardRpc()
  ..on('doc.list', (p) => {'items': _rows, 'total': 2})
  ..onValue('doc.get', invoiceJson(status: 'POSTED'));

/// The key under which the layout of the journal of all types is kept.
final _kept = GridLayoutChoice.storeKey('journal.all');

void main() {
  group('the filters', () {
    testWidgets('a phone: folded under «Відбір» with what is chosen beside '
        'it; the button opens and folds them', (tester) async {
      final app = await pumpApp(
        tester,
        _rpc(),
        location: '/documents',
        window: WindowSize.phone,
      );
      final journal = app.journal;
      expect(journal.filtersShown, isFalse);
      expect(journal.filterSummary, 'Усі види · 01.03.2026–31.03.2026');
      // The rows have the height the filters took.
      expect(journal.table.rowCount, 2);

      await journal.filterToggle.touch();
      expect(journal.filtersShown, isTrue);
      await journal.filterStatus('Чернетки');
      expect(
        journal.filterSummary,
        'Усі види · 01.03.2026–31.03.2026 · Чернетки',
      );
      await journal.search('Бета');
      expect(journal.filterSummary, endsWith('· «Бета»'));

      await journal.filterToggle.touch();
      expect(journal.filtersShown, isFalse);
    });

    testWidgets('a phone held landscape folds them too', (tester) async {
      final app = await pumpApp(
        tester,
        _rpc(),
        location: '/documents',
        window: WindowSize.phoneLandscape,
      );
      expect(app.journal.filtersShown, isFalse);
      expect(app.journal.filterToggle, isShown);
    });

    testWidgets('a tablet and the desktop show them as before, without '
        '«Відбір»', (tester) async {
      for (final window in [WindowSize.tablet, const Size(1280, 700)]) {
        final app = await pumpApp(
          tester,
          _rpc(),
          location: '/documents',
          window: window,
        );
        expect(app.journal.filtersShown, isTrue, reason: '$window');
        expect(app.journal.filterToggle, isNotShown, reason: '$window');
      }
    });
  });

  group('«Таблиця / Картки» in the table (Т15)', () {
    testWidgets('the desktop: the button in the corner of the header lays '
        'the rows out as cards and is kept; at the end of the bar over the '
        'cards it brings the table back; «⋮» has no switch', (tester) async {
      final app = await pumpApp(tester, _rpc(), location: '/documents');
      final journal = app.journal;
      expect(journal.table.showsCards, isFalse);
      final menu = await journal.moreActions.open();
      expect(menu.extraIds, isEmpty);
      await journal.keys.escape();
      final toggle = journal.table.layoutToggle;
      expect(toggle.tooltip, 'Показати картками');
      await toggle.cards();
      expect(journal.table.showsCards, isTrue);
      expect(app.store.getString(_kept), 'cards');
      expect(journal.table.cardsSortButton, isShown);
      expect(journal.table.layoutToggle.tooltip, 'Показати таблицею');

      await journal.table.layoutToggle.table();
      expect(journal.table.showsCards, isFalse);
      expect(app.store.getString(_kept), isNull);
    });

    testWidgets('a phone: cards; a finger switches them to the table and '
        'back — the table keeps the switch in its header', (tester) async {
      final app = await pumpApp(
        tester,
        _rpc(),
        location: '/documents',
        window: WindowSize.phone,
      );
      final journal = app.journal;
      expect(journal.table.showsCards, isTrue);
      await journal.table.layoutToggle.touchTable();
      expect(journal.table.showsCards, isFalse);
      expect(app.store.getString(_kept), 'table');

      expect(journal.table.layoutToggle, isShown);
      expect(journal.table.layoutToggle.tooltip, 'Показати картками');
      await journal.table.layoutToggle.touchCards();
      expect(journal.table.showsCards, isTrue);
      expect(app.store.getString(_kept), isNull);
    });

    testWidgets('a kept choice opens the journal in it', (tester) async {
      final app = await pumpApp(
        tester,
        _rpc(),
        location: '/documents',
        store: {'session.period': '2026-03', _kept: 'cards'},
      );
      expect(app.journal.table.showsCards, isTrue);
    });
  });
}
