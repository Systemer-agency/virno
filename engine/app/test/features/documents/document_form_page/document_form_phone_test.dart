// Tests the generic document form on a phone: the strips, the header, the table
// part, the totals and the postings are in one scroll, every header field is
// painted, and the title bar keeps the single main button «Провести ▾» (with
// «Записати» in its menu), while the other buttons, including those of the
// modules, are entries of «⋮». The type and the module are made up for the
// test: the form does this for any type and any addition to `documentForm`.
import 'dart:math' as math;

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/modules/client_module.dart';
import 'package:oblik/core/ui/actions/app_action.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/core/ui/form_grid/form_grid.dart';
import 'package:oblik/features/documents/document_extensions.dart';
import 'package:oblik/features/documents/document_slots.dart';
import 'package:oblik/modules.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

const _type = 'test_phone.parcel';
const _docId = '0192f000-0000-7000-8000-0000000000f1';

/// A type of a module the program does not have: a header of five fields,
/// one table part, posted.
final _meta = <String, Object?>{
  'code': _type,
  'label': 'Посилка тестового модуля',
  'labelPlural': 'Посилки тестового модуля',
  'module': 'test_phone',
  'fields': [
    {
      'name': 'counterparty',
      'label': 'Одержувач',
      'kind': 'REF',
      'refType': 'counterparty',
      'required': true,
    },
    {
      'name': 'warehouse',
      'label': 'Склад відправлення',
      'kind': 'REF',
      'refType': 'warehouse',
    },
    {'name': 'route', 'label': 'Маршрут', 'kind': 'STRING'},
    {'name': 'due', 'label': 'Строк доставки', 'kind': 'DATE'},
    {'name': 'note', 'label': 'Примітка до посилки', 'kind': 'STRING'},
  ],
  'tables': [
    {
      'name': 'lines',
      'label': 'Вміст',
      'fields': [
        {
          'name': 'item',
          'label': 'Номенклатура',
          'kind': 'REF',
          'refType': 'item',
          'required': true,
        },
        {'name': 'qty', 'label': 'Кількість', 'kind': 'QTY'},
        {'name': 'amount', 'label': 'Сума', 'kind': 'AMOUNT'},
      ],
    },
  ],
  'basedOn': <String>[],
  'postable': true,
  'printable': true,
  'printForms': [
    {'code': 'parcel', 'label': 'Опис вкладення', 'default': true},
  ],
};

JsonMap _doc({String status = 'POSTED', int rows = 2}) => {
  'id': _docId,
  'type': _type,
  'org': orgId,
  'number': 'ПС-000007',
  'date': '2026-03-15',
  'seq': 7,
  'status': status,
  'deletionMark': false,
  'version': 2,
  'typeLabel': 'Посилка тестового модуля',
  r'org$': 'ТОВ «Приклад Трейд»',
  'comment': '',
  'header': {
    'counterparty': alphaId,
    r'counterparty$': 'ТОВ «Альфа»',
    'warehouse': warehouseId,
    r'warehouse$': 'Основний склад',
    'route': 'Київ — Львів',
    'due': '2026-03-20',
    'note': 'Крихке',
  },
  'tables': {
    'lines': [
      for (var i = 0; i < rows; i++)
        {
          'item': itemChairId,
          r'item$': 'Стілець офісний',
          'qty': '1.000',
          'amount': '600.00',
        },
    ],
  },
  'totals': {'total': '${600 * rows}.00'},
};

/// What the test module adds to every document form.
var _pressed = <String>[];
final _module = ClientModule(
  'test_phone',
  label: 'Тестовий модуль',
  contributes: [
    documentForm.add(
      DocumentExtension(
        actions: (_) => [
          AppAction(
            id: 'test-phone-weigh',
            label: 'Зважити посилку',
            run: () async {
              _pressed.add('weigh');
              return null;
            },
          ),
        ],
        banner: (_) => const NoticeBanner(
          key: Key('test-phone-banner'),
          tone: StatusTone.warning,
          strip: true,
          text: 'Посилку ще не передано перевізникові',
        ),
        menu: (_) => [
          DocumentMenuEntry(
            id: 'test-phone-track',
            label: 'Відстежити посилку',
            icon: DsIcons.box,
            onPressed: () => _pressed.add('track'),
          ),
        ],
      ),
    ),
  ],
);

FakeRpc _rpc({String status = 'POSTED', int rows = 2}) => standardRpc()
  ..onValue('meta.documentTypes', [_meta, ...documentTypes])
  ..onValue('doc.get', _doc(status: status, rows: rows));

Future<TestApp> _open(
  WidgetTester tester, {
  required Size window,
  String status = 'POSTED',
  int rows = 2,
}) {
  _pressed = [];
  return pumpApp(
    tester,
    _rpc(status: status, rows: rows),
    location: '/documents/$_docId',
    modules: [...clientModules, _module],
    window: window,
  );
}

void main() {
  testWidgets('a phone: the strip of the module, the header, the table part, '
      'the totals and the postings stand in one scroll, top to bottom, '
      'without a divider', (tester) async {
    final app = await _open(tester, window: WindowSize.phone);
    final form = app.documentForm;
    final body = form.body;
    expect(form.hasSplit, isFalse);
    expect(body.isOneScroll, isTrue);
    expect(body.hasAfter, isTrue);
    // The module's strip is in the scroll, above the header.
    final banner = body.byKey(
      NoticeBannerHarness.kind,
      const Key('test-phone-banner'),
    );
    expect(banner, isShown);
    final header = form.field('counterparty').rect;
    expect(banner.rect.bottom, lessThanOrEqualTo(header.top));
    // The header, the table part, the footer and the postings in order.
    final rest = body.boxOf(FormBody.restKey);
    final footer = body.boxOf(FormBody.footerKey);
    final after = body.boxOf(FormBody.afterKey);
    expect(rest.top, greaterThan(header.bottom));
    expect(footer.top, greaterThanOrEqualTo(rest.bottom));
    expect(after.top, greaterThanOrEqualTo(footer.bottom));
    // A short table part keeps its least height, not the whole scroll: the
    // totals and the postings follow right under it.
    expect(rest.height, DsForm.tableMinHeight);
    // The table part is under the fold: what is far below is not drawn yet.
    await body.scrollBy(rest.height);
    expect(app.documentForm.table('lines').rowCount, 2);
    // Scrolling reaches the postings, and the strip scrolls off the top.
    await body.scrollToEnd();
    final pane = body.fieldsPane.rect;
    final shown = body.boxOf(FormBody.afterKey);
    expect(shown.top, greaterThanOrEqualTo(pane.top));
    expect(shown.bottom, lessThanOrEqualTo(pane.bottom + 0.5));
    expect(banner.isVisible, isFalse);
  });

  testWidgets('a phone: every field of the header of a posted document is '
      'painted, none is hidden as cut by a pane of its own (defect 6)', (
    tester,
  ) async {
    final app = await _open(tester, window: WindowSize.phoneLandscape);
    final form = app.documentForm;
    for (final name in ['counterparty', 'warehouse', 'route', 'due', 'note']) {
      await form.field(name).ensureVisible();
      expect(form.body.hiddenUnits, 0, reason: name);
      expect(form.field(name).value, isNotEmpty, reason: name);
    }
  });

  testWidgets('a phone held sideways: a table part longer than the scroll '
      'keeps a strip of the form in sight and scrolls its rows inside its '
      'box', (tester) async {
    final app = await _open(
      tester,
      window: WindowSize.phoneLandscape,
      rows: 40,
    );
    final body = app.documentForm.body;
    expect(
      body.boxOf(FormBody.restKey).height,
      math.max(
        DsForm.tableMinHeight,
        body.fieldsPane.size.height - FormBody.flowGrip,
      ),
    );
    await body.scrollToBox(FormBody.restKey);
    final form = app.documentForm;
    expect(form.table('lines').rowCount, 40);
    expect(form.table('lines').isVisible, isTrue);
    // The row buttons are reachable, and once a finger is used their tooltips
    // name no shortcut.
    await form.moveRowDownButton.ensureVisible();
    expect(form.moveRowDownButton.tooltip, 'Перемістити вниз (Ctrl+↓)');
    await form.moveRowUpButton.touch();
    expect(form.moveRowDownButton.tooltip, 'Перемістити вниз');
  });

  testWidgets('a phone upright: «Провести ▾» stays a button, the action of '
      'the module, «Скасувати проведення», «Друк» and the entry of the module '
      'are in «⋮» and run from there', (tester) async {
    final app = await _open(tester, window: WindowSize.phone);
    final form = app.documentForm;
    expect(form.toolbarLabels, ['Провести', 'Ще: Провести, Записати']);
    expect(form.printButton, isNotShown);
    final menu = await form.openMore();
    final labels = menu.labels;
    expect(labels, contains('Зважити посилку'));
    expect(labels, contains('Скасувати проведення'));
    expect(labels, contains('Друк'));
    expect(labels, contains('Відстежити посилку'));
    // The moved buttons come first.
    expect(labels.indexOf('Зважити посилку'), 0);
    await menu.entry('Зважити посилку').tap();
    expect(_pressed, ['weigh']);
    final again = await form.openMore();
    await again.entry('Відстежити посилку').tap();
    expect(_pressed, ['weigh', 'track']);
  });

  testWidgets('a finger: the entries of «⋮» say no keys; the mouse: they do', (
    tester,
  ) async {
    final app = await _open(tester, window: WindowSize.phone);
    final form = app.documentForm;
    var menu = await form.openMore();
    expect(menu.labels, contains('Довідка про документ (F1)'));
    expect(menu.labels, contains('Результат проведення (Ctrl+Shift+D)'));
    // Esc closes the menu: the menu, taller than the space under its button,
    // covers it.
    await app.screen.keys.escape();
    expect(menu.isOpen, isFalse);
    await form.moreButton.touch();
    menu = MenuHarness(tester);
    expect(menu.labels, contains('Довідка про документ'));
    expect(menu.labels, contains('Результат проведення'));
    expect(menu.labels, isNot(contains('Довідка про документ (F1)')));
  });

  testWidgets('a phone: «Результат проведення» of «⋮» opens the postings and '
      'scrolls the form to them', (tester) async {
    final app = await _open(tester, window: WindowSize.phoneLandscape);
    final form = app.documentForm;
    final body = form.body;
    final start = body.boxOf(FormBody.afterKey).top;
    await form.openPanel('movements');
    expect(body.boxOf(FormBody.afterKey).top, lessThan(start));
    expect(
      body.boxOf(FormBody.afterKey).bottom,
      lessThanOrEqualTo(body.fieldsPane.rect.bottom + 0.5),
    );
  });

  testWidgets(
    'a tablet and a desktop keep the divider and the buttons, without «Дт/Кт»',
    (tester) async {
      final app = await _open(tester, window: WindowSize.tabletLandscape);
      final form = app.documentForm;
      expect(form.hasSplit, isTrue);
      expect(form.body.isOneScroll, isFalse);
      expect(form.body.hasAfter, isFalse);
      expect(form.toolbarLabels, contains('Зважити посилку'));
      expect(form.page.actionLabels, isNot(contains('Дт/Кт')));
    },
  );
}
