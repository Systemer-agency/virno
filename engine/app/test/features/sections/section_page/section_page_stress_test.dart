// A stress test of a section's workplace (new modules must look as good): a
// made-up module with 0, 1 and 12 signals, names and sentences far longer than
// any real one, 1 and 9 «Створити» actions, and 0 and 30 «Усе в розділі»
// entries, on a phone, a tablet, a laptop and a wide screen. There must be no
// overflow, no text cut across a line and no empty band between the blocks.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/fixtures_workspace.dart';
import '../../../support/test_app.dart';
import 'section_page_harness.dart';

const _long =
    'Дуже довга назва показника вигаданого модуля, що не вміщується ні в '
    'один, ні у два рядки плитки на жодній ширині вікна';

const _longText =
    'Речення сервера, довше за будь-яке справжнє: на 1 234 567,89 грн, '
    'найстаріший — 412 днів, строк подання минув 30.10.2026, а ще три '
    'організації й п\'ять договорів, які треба перевірити до кінця місяця';

/// The made-up section «Стрес»: [signals] signals, [actions] actions,
/// [items] entries (a third of them journals).
JsonMap _section({
  required int signals,
  required int actions,
  required int items,
}) => {
  'code': 'stress',
  'label': 'Стрес',
  'icon': 'folder',
  'order': 999,
  'visible': true,
  'groups': [
    if (items > 0)
      for (final (g, kind) in const [
        ('documents', 'DOCUMENT'),
        ('catalogs', 'CATALOG'),
        ('reports', 'REPORT'),
      ])
        {
          'code': g,
          'label': switch (g) {
            'documents' => 'Документи',
            'catalogs' => 'Довідники',
            _ => 'Звіти',
          },
          'items': [
            for (var i = 0; i < items ~/ 3; i++)
              {
                'kind': kind,
                'code': 'stress.$g$i',
                'label': i.isEven
                    ? 'Пункт $i'
                    : 'Дуже довгий пункт $i вигаданого модуля з назвою на '
                          'кілька рядків покажчика',
                'order': i,
                'create': kind == 'DOCUMENT',
                'module': 'stress',
              },
          ],
        },
  ],
  'workspace': {
    'summary': 'Вигаданий модуль для перевірки розкладки робочого місця',
    'actions': [
      for (var i = 0; i < actions; i++)
        {
          'code': 'stress.action$i',
          'label': i == 1 ? 'Дуже довга дія «Створити» номер $i' : 'Дія $i',
          'hint': _longText,
          'order': i,
          'target': {'kind': 'NEW_DOCUMENT', 'type': 'stress.documents0'},
        },
    ],
    'signals': [
      for (var i = 0; i < signals; i++)
        {
          'code': 'stress.signal$i',
          'label': i.isEven ? _long : 'Показник $i',
          'order': i,
          'cost': 'LIGHT',
          'scope': 'PERIOD',
          'explain': _longText,
        },
    ],
  },
};

FakeRpc _rpc(JsonMap section, int signals) {
  final rpc = standardRpc()..on('doc.list', (p) => page(const []));
  fakeWorkspace(rpc);
  final base = rpc.handlerOf('meta.sections')!;
  rpc.on(
    'meta.sections',
    (p) async => [...asJsonList(await base(p), 'meta.sections'), section],
  );
  fakeSignals(rpc, {
    for (var i = 0; i < signals; i++)
      'stress.signal$i': signalView(
        'stress.signal$i',
        i * 1234 + 1,
        text: i.isEven ? _longText : 'коротко',
        severity: const ['ERROR', 'WARNING', 'INFO'][i % 3],
        target: const {'kind': 'REPORT', 'code': 'stress.reports0'},
      ),
  });
  return rpc;
}

void main() {
  const windows = [
    Size(390, 844),
    Size(820, 1180),
    Size(1440, 900),
    Size(2560, 1440),
  ];
  const cases = [
    (signals: 0, actions: 1, items: 0),
    (signals: 1, actions: 1, items: 30),
    (signals: 12, actions: 9, items: 30),
    (signals: 12, actions: 9, items: 0),
  ];
  for (final c in cases) {
    for (final window in windows) {
      testWidgets(
        '${c.signals} signals, ${c.actions} actions, ${c.items} entries, '
        '${window.width.toInt()}×${window.height.toInt()}: no overflow, no '
        'text cut across, no empty band between the blocks',
        (tester) async {
          final app = await pumpApp(
            tester,
            _rpc(
              _section(signals: c.signals, actions: c.actions, items: c.items),
              c.signals,
            ),
            location: '/section/stress',
            window: window,
          );
          // An overflow is an exception of the test itself.
          expect(tester.takeException(), isNull);
          final page = app.harness(SectionPageHarness.kind);
          expect(page.textsCutAcross, isEmpty);
          if (c.actions > 0) {
            expect(page.actions.labels, hasLength(c.actions));
            expect(page.actions.scrollsSideways, isFalse);
            if (window.width < 600) {
              // A phone: a grid of two columns, at most four buttons, the rest
              // behind «Ще», each as high as a finger.
              expect(page.actions.isGrid, isTrue);
              expect(
                page.actions.shownLabels.length,
                lessThanOrEqualTo(DsWorkspace.actionGridShown),
              );
              for (final b in page.actions.cards) {
                expect(b.height, greaterThanOrEqualTo(DsSize.touchTarget));
              }
              expect(page.has(FloatingActionHarness.kind), isFalse);
            } else {
              // A grid of at most two rows, with cells of one width.
              expect(page.actions.isCells, isTrue);
              expect(
                page.actions.rowCount,
                lessThanOrEqualTo(DsWorkspace.actionRows),
              );
              expect(page.actions.cellWidths, hasLength(1));
            }
          }
          // The tiles of a row are equally tall and never lower than the token.
          if (c.signals > 0) {
            final tiles = page.attention.tiles;
            expect(tiles, isNotEmpty);
            final rows = <double, Set<double>>{};
            for (final t in tiles) {
              (rows[t.rect.top] ??= {}).add(t.rect.height);
              if (window.width > 600) {
                expect(
                  t.height,
                  greaterThanOrEqualTo(DsWorkspace.signalLineHeight),
                );
              }
            }
            for (final heights in rows.values) {
              expect(heights, hasLength(1));
            }
          }
          // The blocks are stacked: no band between them is taller than the gap
          // between blocks, the key legend and the padding of the index card.
          final blocks = page.blockRects
            ..sort((a, b) => a.top.compareTo(b.top));
          for (var i = 1; i < blocks.length; i++) {
            final above = blocks[i - 1];
            final below = blocks[i];
            // The blocks are side by side (the index next to the main column).
            if (below.left >= above.right || above.left >= below.right) {
              continue;
            }
            final gap = below.top - above.bottom;
            expect(
              gap,
              lessThanOrEqualTo(
                DsWorkspace.blockGap +
                    DsWorkspace.indexPadding +
                    DsSpace.md +
                    (page.legend.exists ? page.legend.size.height : 0) +
                    1,
              ),
              reason: 'between ${i - 1} and $i',
            );
          }
        },
      );
    }
  }
}
