// Tests the rules of the screen run (`screen_rules.dart`): each one finds what
// breaks it and leaves alone what keeps it.
import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/models/meta.dart';
import 'package:oblik/core/ui/dense_table/dense_table.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/core/ui/fields/field_editor/field_editor.dart';

import '../support/dialog_host.dart';
import '../support/screen_fixtures.dart';
import '../support/test_app.dart';
import 'harness.dart';
import 'screen_rules.dart';

FieldEditor _field(String name) => FieldEditor(
  meta: FieldMeta.fromJson({
    'name': name,
    'label': 'Поле $name',
    'kind': 'STRING',
  }),
  value: null,
  onChanged: (_, _, {required commit}) {},
);

Widget _table(String key) => DenseTable<String>(
  key: Key(key),
  rows: const ['Січень', 'Лютий'],
  rowKey: (r) => r,
  columns: [
    GridColumn(
      id: 'month',
      role: ColumnRole.date,
      label: 'Місяць',
      value: (r) => r,
    ),
  ],
);

void main() {
  testWidgets(
    'a cut sum, a cut header of a column, a cut caption are '
    'found; a cut caption a tooltip gives whole is not, nor a text not seen',
    (tester) async {
      await pumpHost(
        tester,
        const Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            SizedBox(
              width: 40,
              child: Text(
                '12 345 678,90',
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
              ),
            ),
            SizedBox(width: 30, child: GridHeaderLabel('Кількість')),
            SizedBox(
              width: 40,
              child: Text(
                'Банк і каса',
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
              ),
            ),
            Tooltip(
              message: 'Місцеві податки',
              child: SizedBox(
                width: 40,
                child: Text(
                  'Місцеві податки',
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                ),
              ),
            ),
            SizedBox(width: 400, child: Text('1 440,00')),
            // The hint of a filled field is faded out, so it is not seen and
            // not cut.
            Opacity(
              opacity: 0,
              child: SizedBox(
                width: 30,
                child: Text(
                  'ДД.ММ.РРРР',
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                ),
              ),
            ),
          ],
        ),
      );
      final found = ScreenHarness(tester).cutBreaches();
      expect(
        [for (final b in found) b.rule],
        unorderedEquals([
          ScreenRule.sumCut,
          ScreenRule.headerCut,
          ScreenRule.textCut,
        ]),
      );
      expect(found.map((b) => b.detail).join('\n'), isNot(contains('Місцеві')));
      expect(found.map((b) => b.detail).join('\n'), isNot(contains('ДД.ММ')));
    },
  );

  testWidgets('a table of a fixed height over an empty part of the window is '
      'an empty strip; a table to the bottom of the window is not', (
    tester,
  ) async {
    await pumpHost(
      tester,
      Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          SizedBox(width: 400, height: 200, child: _table('short')),
          const SizedBox(width: 20),
          Expanded(child: _table('full')),
        ],
      ),
      window: const Size(1280, 700),
    );
    final found = ScreenHarness(tester).stripBreaches();
    expect(found, hasLength(1));
    expect(found.single.rule, ScreenRule.emptyStrip);
    expect(found.single.detail, contains('під нею'));
  });

  testWidgets('a table framed by a card of its own size (a table part of a '
      'document) is judged by the window; a table in a card that holds more '
      'ends at the card', (tester) async {
    await pumpHost(
      tester,
      Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          // The frame of a table part (document_tables.dart) has no extra room
          // inside, so the empty window under it is a strip.
          SizedBox(
            width: 400,
            height: 200,
            child: Card(margin: EdgeInsets.zero, child: _table('framed')),
          ),
          const SizedBox(width: 4),
          // In a card of the dashboard, the table ends at the card's padding.
          Expanded(
            child: Card(
              margin: EdgeInsets.zero,
              child: Padding(
                padding: const EdgeInsets.all(16),
                child: _table('held'),
              ),
            ),
          ),
        ],
      ),
      window: const Size(1280, 700),
    );
    final found = ScreenHarness(tester).stripBreaches();
    expect(found, hasLength(1));
    expect(found.single.detail, contains('під нею'));
  });

  testWidgets('a field under the bottom of a box that does not scroll is not '
      'reachable, nor one cut by a pane inside something that scrolls; a field '
      'that scrolling brings into sight is', (tester) async {
    await pumpHost(
      tester,
      Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          SizedBox(
            width: 300,
            height: 120,
            child: ClipRect(
              child: OverflowBox(
                alignment: Alignment.topCenter,
                maxHeight: 2000,
                child: Column(
                  children: [const SizedBox(height: 900), _field('cut')],
                ),
              ),
            ),
          ),
          SizedBox(
            width: 300,
            height: 120,
            child: SingleChildScrollView(
              child: Column(
                children: [const SizedBox(height: 900), _field('scrolled')],
              ),
            ),
          ),
          // A pane of 30 px inside something that scrolls: scrolling brings the
          // pane into sight, but the field stays cut by it.
          SizedBox(
            width: 300,
            height: 120,
            child: SingleChildScrollView(
              child: Column(
                children: [
                  const SizedBox(height: 900),
                  SizedBox(
                    height: 30,
                    child: ClipRect(
                      child: OverflowBox(
                        alignment: Alignment.topCenter,
                        maxHeight: 400,
                        child: Column(
                          children: [
                            const SizedBox(height: 40),
                            _field('boxed'),
                          ],
                        ),
                      ),
                    ),
                  ),
                ],
              ),
            ),
          ),
        ],
      ),
      window: const Size(1280, 700),
    );
    final found = await ScreenHarness(tester).reachBreaches();
    expect([for (final b in found) b.place], ['field:cut', 'field:boxed']);
    expect(found.map((b) => b.detail), everyElement(contains('обрізане')));
  });

  test('an overflow of the layout is a breach at its place in lib/; another '
      'error is not', () {
    final b = overflowBreach(
      FlutterErrorDetails(
        exception: FlutterError(
          'A RenderFlex overflowed by 130 pixels on the right.',
        ),
        informationCollector: () => [
          DiagnosticsNode.message(
            'Row:file:///app/lib/features/hr/staffing_page/'
            'staffing_page.dart:472:16',
          ),
        ],
      ),
    );
    expect(b?.rule, ScreenRule.overflow);
    expect(b?.place, 'lib/features/hr/staffing_page/staffing_page.dart:472');
    expect(b?.detail, contains('130 px'));
    expect(
      overflowBreach(FlutterErrorDetails(exception: StateError('інша'))),
      isNull,
    );
  });

  testWidgets('a field of a page under a dialog is not a field out of reach; '
      'the same field covered by a part of the page is', (tester) async {
    late BuildContext host;
    await pumpHost(
      tester,
      Builder(
        builder: (context) {
          host = context;
          return Stack(
            children: [
              Align(alignment: Alignment.topLeft, child: _field('page')),
              Positioned(
                left: 0,
                top: 0,
                right: 0,
                height: 200,
                child: GestureDetector(
                  behavior: HitTestBehavior.opaque,
                  onTap: () {},
                ),
              ),
            ],
          );
        },
      ),
      window: const Size(1280, 700),
    );
    expect(
      [for (final b in await ScreenHarness(tester).reachBreaches()) b.place],
      ['field:page'],
    );
    unawaited(
      showDialog<void>(
        context: host,
        builder: (_) => const Center(child: SizedBox(width: 100, height: 100)),
      ),
    );
    await tester.pumpAndSettle();
    expect(await ScreenHarness(tester).reachBreaches(), isEmpty);
    Navigator.of(host).pop();
    await tester.pumpAndSettle();
    // A dialog of the app's own host (no route) also makes the page wait.
    await pumpHost(
      tester,
      Stack(
        children: [
          Align(alignment: Alignment.topLeft, child: _field('page')),
          const Positioned.fill(child: ModalBarrier(dismissible: false)),
          const Center(
            child: AppDialog(title: 'Діалог', child: SizedBox(height: 40)),
          ),
        ],
      ),
      window: const Size(1280, 700),
    );
    expect(await ScreenHarness(tester).reachBreaches(), isEmpty);
  });

  testWidgets('a main button in a dialog outside DialogPrimary is found; '
      'the main button of DialogPrimary is not, nor a dangerous one', (
    tester,
  ) async {
    await pumpHost(
      tester,
      Row(
        children: [
          Expanded(
            child: AppDialog(
              title: 'Головна кнопка в actions',
              semanticsId: 'dialog:no-submit',
              actions: [
                FilledButton(
                  key: const Key('stray'),
                  onPressed: () {},
                  child: const Text('OK'),
                ),
              ],
              child: const SizedBox(height: 40),
            ),
          ),
          Expanded(
            child: AppDialog(
              title: 'Небезпечна дія',
              semanticsId: 'dialog:danger',
              primary: DialogPrimary.dangerous(
                onPressed: () {},
                label: const Text('Видалити'),
              ),
              child: const SizedBox(height: 40),
            ),
          ),
          Expanded(
            child: AppDialog(
              title: 'З Ctrl+Enter',
              semanticsId: 'dialog:submit',
              primary: DialogPrimary.button(
                onPressed: () {},
                label: const Text('OK'),
              ),
              child: const SizedBox(height: 40),
            ),
          ),
        ],
      ),
    );
    final found = ScreenHarness(tester).dialogBreaches();
    expect([for (final b in found) b.place], ['stray']);
  });

  testWidgets('a button without an identifier in the semantics tree is '
      'found; one with it is not', (tester) async {
    final semantics = tester.ensureSemantics();
    await pumpHost(
      tester,
      Row(
        children: [
          TextButton(onPressed: () {}, child: const Text('Без адреси')),
          Semantics(
            identifier: 'action:with-id',
            container: true,
            child: TextButton(onPressed: () {}, child: const Text('З адресою')),
          ),
        ],
      ),
    );
    final found = ScreenHarness(tester).semanticsBreaches();
    semantics.dispose();
    expect([for (final b in found) b.place], ['«Без адреси»']);
  });

  testWidgets('the main table of a document form: the rows wholly in sight '
      'are counted, a table part with no room is none; fewer than eight at '
      '1280×700 is a breach («на 1280×700 видно 3 з 31»)', (tester) async {
    final app = await pumpApp(
      tester,
      screenRpc(),
      location: '/documents/${sampleDocumentId(_salesInvoice())}',
      window: const Size(1280, 700),
    );
    // The form keeps its eight rows at 1280×700.
    expect(
      app.screen.shownRows('goods'),
      greaterThanOrEqualTo(ScreenRules.tableBudgetRows),
    );
    expect(app.screen.budgetBreaches('goods', sampleRows), isEmpty);
    // A window lower than the budget: fewer than eight is a breach.
    tester.view.physicalSize = const Size(1280, 520);
    await tester.pumpAndSettle();
    final small = app.screen.shownRows('goods');
    expect(small, lessThan(ScreenRules.tableBudgetRows));
    expect(app.screen.budgetBreaches('goods', sampleRows), hasLength(1));
    // A table with only as many rows as are seen needs just those.
    expect(app.screen.budgetBreaches('goods', small), isEmpty);
    tester.view.physicalSize = const Size(1920, 1080);
    await tester.pumpAndSettle();
    expect(app.screen.shownRows('goods'), greaterThan(small));
  });
}

/// The index of `trade.sales_invoice` in the metadata of the build.
int _salesInvoice() => dumpedDocumentTypes.indexWhere(
  (t) => (t! as Map)['code'] == 'trade.sales_invoice',
);
