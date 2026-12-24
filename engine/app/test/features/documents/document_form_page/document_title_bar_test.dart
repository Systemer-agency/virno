// The title bar of the document form stays on one line where it had one before
// its actions came from the model: a draft, a posted document and a document of
// the closed period at 1280×700. A type with a long command from its module has
// at most one line of buttons under the title, and a wide screen always has one
// line.
import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/modules/client_module.dart';
import 'package:oblik/core/theme/app_theme.dart';

import '../../../harness_core/harness.dart';
import '../../../shell/place_actions/place_actions_harness.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';
import '../../../support/test_panel_module.dart';

const _reason =
    'Період закрито: дата заборони змін 31.03.2026. Документи з датою '
    '15.03.2026 змінювати не можна';

JsonMap _meta({bool command = false}) => {
  ...deepCopyMap(salesInvoiceMeta),
  'label': 'Надходження товарів і послуг',
  if (command)
    'commands': [
      {
        'method': 'hr.shiftRoster.fill',
        'label': 'Заповнити за циклом графіка',
        'hint': 'Зміни за графіком роботи',
      },
    ],
};

JsonMap _posted({bool locked = false}) => {
  ...invoiceJson(status: 'POSTED'),
  if (locked) ...{
    'fieldStates': {
      '': {'readOnly': true, 'hint': _reason},
      'goods': {'readOnly': true, 'hint': _reason},
    },
    'availableActions': [
      for (final id in ['edit', 'post', 'unpost', 'markDeletion'])
        {'id': id, 'enabled': false, 'reason': _reason},
    ],
  },
};

Future<PageFrameHarness> _open(
  WidgetTester tester, {
  required Size size,
  JsonMap? doc,
  bool command = false,
  List<ClientModule>? modules,
}) async {
  final rpc = standardRpc()
    ..onValue('meta.documentTypes', [
      _meta(command: command),
      ...documentTypes.skip(1),
    ])
    ..onValue('doc.new', invoiceJson(id: null))
    ..onValue('doc.get', doc ?? invoiceJson());
  final app = await pumpApp(
    tester,
    rpc,
    location: doc == null
        ? '/documents/new/trade.sales_invoice'
        : '/documents/$invoiceId',
    modules: modules,
  );
  tester.view.physicalSize = size;
  await tester.pumpAndSettle();
  return app.documentForm.page;
}

/// The widths of the bar are the point: the real font of the app, not the
/// square glyphs of the test font.
Future<void> _loadAppFont() async {
  final loader = FontLoader(AppTheme.fontFamily);
  for (final f in ['Regular', 'Medium', 'SemiBold', 'Bold']) {
    final bytes = File('assets/fonts/InterTight-$f.ttf').readAsBytesSync();
    loader.addFont(Future.value(ByteData.sublistView(bytes)));
  }
  await loader.load();
}

void main() {
  setUpAll(_loadAppFont);
  const narrow = Size(1280, 700);
  const wide = Size(1920, 1080);

  for (final size in [narrow, wide]) {
    final at = '${size.width.toInt()}×${size.height.toInt()}';

    testWidgets('$at: a new document — one line', (tester) async {
      final page = await _open(tester, size: size);
      expect(page.actionsUnderTitle, isFalse);
      // A draft has no «Скасувати проведення» button: it is in «⋮».
      expect(page.actionLabels, isNot(contains('Скасувати проведення')));
    });

    // At 1280, «На підставі ▾» would push the buttons of a posted document
    // under the title; one «Провести ▾» instead of three buttons and no «Дт/Кт»
    // keep them beside the title.
    testWidgets('$at: a posted document — one line', (tester) async {
      final page = await _open(tester, size: size, doc: _posted());
      expect(page.actionLines, 1);
      expect(page.actionsUnderTitle, isFalse);
      expect(page.actionLabels, isNot(contains('Дт/Кт')));
      expect(page.actionLabels, contains('Скасувати проведення'));
      expect(
        ScreenHarness(tester).button(const Key('doc-based-on-button')),
        isShown,
      );
    });

    testWidgets('$at: a posted document of the closed period — one line, '
        'without the buttons the strip explains', (tester) async {
      final page = await _open(tester, size: size, doc: _posted(locked: true));
      expect(page.actionsUnderTitle, isFalse);
      expect(page.actionLabels, isNot(contains('Записати (Ctrl+S)')));
      expect(page.actionLabels, isNot(contains('Провести (Ctrl+Enter)')));
      expect(page.actionLabels, isNot(contains('Скасувати проведення')));
    });

    // The icon that a module puts beside «Провести» is an action of a draft:
    // «Тестова панель» offers none for a posted document.
    testWidgets('$at: a new document with an action beside «Провести» — '
        'one line', (tester) async {
      final page = await _open(tester, size: size, modules: withTestPanel());
      expect(page.has(PlaceActionsHarness.kind), isTrue);
      expect(page.actionsUnderTitle, isFalse);
    });

    // A saved draft has more of its buttons enabled than a new one («На
    // підставі ▾», «Друк»): the icon still keeps one line of buttons.
    testWidgets('$at: a saved draft with an action beside «Провести» — one '
        'line of buttons', (tester) async {
      final page = await _open(
        tester,
        size: size,
        doc: invoiceJson(),
        modules: withTestPanel(),
      );
      expect(page.has(PlaceActionsHarness.kind), isTrue);
      expect(page.actionLines, 1);
      if (size == wide) expect(page.actionsUnderTitle, isFalse);
    });

    testWidgets('$at: a type with a command of its module — at most one '
        'line of buttons', (tester) async {
      final page = await _open(tester, size: size, command: true);
      expect(page.actionLines, 1);
      if (size == wide) expect(page.actionsUnderTitle, isFalse);
    });
  }

  testWidgets('the hint of a module command is the tooltip of its button', (
    tester,
  ) async {
    await _open(tester, size: wide, command: true);
    expect(
      ScreenHarness(tester)
          .button(const Key('action-hr.shiftRoster.fill'))
          .tooltip,
      'Зміни за графіком роботи',
    );
  });
}
