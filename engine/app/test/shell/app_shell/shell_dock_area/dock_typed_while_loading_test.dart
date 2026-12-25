// The keyboard between an opening form and the other receivers of typed text:
// everything typed lands in exactly one place.
// * Ins, the key of a panel and digits immediately: the digits go to the panel;
//   the new form keeps its suggested date, and its autofocus does not take the
//   keyboard from the panel;
// * a module opens a form while the user types in its panel: the panel keeps
//   the keyboard and the typed text; Esc goes to the field of the form;
// * the command palette over an opening form: the text goes to its search.
import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/shell/app_shell/shell_slots.dart';
import 'package:oblik/shell/target_opener.dart';

import '../../../features/documents/document_form_page/document_header_harness.dart';
import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';
import '../../../support/test_panel_module.dart';

const _journal = '/documents?type=trade.sales_invoice';
const _new = '/documents/new/trade.sales_invoice';

FakeRpc _rpc(Completer<void> gate) => standardRpc()
  ..onValue('doc.list', page([invoiceJson()]))
  ..onValue('ui.prefs.set', {'values': <String, Object?>{}})
  ..on('doc.new', (_) async {
    await gate.future;
    return invoiceJson(id: null);
  });

/// The texts of every text field on the screen.
List<String> _texts(TestApp app) => [
  for (final f in app.screen.all(TextFieldHarness.kind)) f.text,
];

/// [typed] is in exactly one text field on the screen.
void _once(TestApp app, String typed) => expect(
  _texts(app).where((t) => t.contains(typed)),
  hasLength(1),
  reason: '«$typed» in ${_texts(app)}',
);

/// An action of the top bar of a module (Ctrl+Shift+F12) that opens a new
/// sales invoice with a prepared date, as the panel of a chat would.
final _prepared = shellTopBarAction.add(
  TopBarAction(
    id: 'test_prepared',
    icon: DsIcons.docAdd,
    tooltip: 'Підготовлена накладна',
    activator: const SingleActivator(
      LogicalKeyboardKey.f12,
      control: true,
      shift: true,
    ),
    onPressed: (c) => c.ref
        .read(targetOpenerProvider)
        .openDocument(
          type: 'trade.sales_invoice',
          body: {
            'type': 'trade.sales_invoice',
            'org': orgId,
            'date': '2026-03-18',
          },
        ),
  ),
);

Future<void> _open(Completer<void> gate, TestApp app) async {
  if (!gate.isCompleted) gate.complete();
  HarnessSettle.reset();
  await app.screen.settle();
}

void main() {
  setUp(testPanelText.clear);

  testWidgets('С1: Ins, the key of the panel and «57» at once — «57» in the '
      'panel only; the date of the new form is the suggested one; Esc — the '
      'date', (tester) async {
    final gate = Completer<void>();
    final app = await pumpApp(
      tester,
      _rpc(gate),
      location: _journal,
      modules: withTestPanel(),
    );
    HarnessSettle.framesOnly();
    await app.journal.keys.send(LogicalKeyboardKey.insert);
    await app.shell.docks.keyThenType(LogicalKeyboardKey.keyL, '57');
    await _open(gate, app);
    expect(app.location, _new);
    expect(testPanelText.text, '57');
    expect(app.shell.docks.panelHasFocus, isTrue);
    final form = app.documentForm;
    expect(form.dateInput.text, '15.03.2026');
    expect(form.dateInput.hasFocus, isFalse);
    _once(app, '57');
    // Back from the panel: the field the form focuses itself.
    await app.shell.keys.escape();
    expect(app.shell.docks.panelHasFocus, isFalse);
    expect(form.dateInput.hasFocus, isTrue);
  });

  testWidgets('Д2: a form a module opens while the person types in its '
      'panel keeps the keyboard in the panel; what is typed goes on there, '
      'the prepared date stays; Esc — the date', (tester) async {
    final rpc = standardRpc()
      ..onValue('doc.new', invoiceJson(id: null))
      ..onValue('ui.prefs.set', {'values': <String, Object?>{}})
      ..on(
        'catalog.get',
        (p) => {'id': p['id'], 'type': 'x', 'code': '', 'name': 'ТОВ «Альфа»'},
      );
    final app = await pumpApp(
      tester,
      rpc,
      location: _journal,
      modules: withTestPanel(),
    );
    await app.shell.docks.keyThenType(LogicalKeyboardKey.keyL, 'питання');
    expect(app.shell.docks.panelHasFocus, isTrue);
    unawaited(
      Future(
        () => app.container
            .read(targetOpenerProvider)
            .openDocument(
              type: 'trade.sales_invoice',
              body: {
                'type': 'trade.sales_invoice',
                'org': orgId,
                'date': '2026-03-18',
                'comment': 'підготовлено',
                'header': {'counterparty': alphaId},
              },
            ),
      ),
    );
    await app.screen.keys.typeKeys(' далі', settle: false);
    await app.screen.settle();
    expect(app.location, startsWith(_new));
    // ignore: avoid_print
    expect(app.shell.docks.panelHasFocus, isTrue);
    final form = app.documentForm;
    expect(form.dateInput.text, '18.03.2026');
    expect(form.dateInput.hasFocus, isFalse);
    await app.shell.keys.typeAtCaret('Z');
    expect(testPanelText.text, endsWith('Z'));
    expect(form.dateInput.text, '18.03.2026');
    await app.shell.keys.escape();
    expect(app.shell.docks.panelHasFocus, isFalse);
    expect(form.dateInput.hasFocus, isTrue);
    expect(
      asJsonMap(rpc.lastParams('doc.recalculate')['doc'])['date'],
      '2026-03-18',
    );
  });

  testWidgets('Д2 by the key of an action of the top bar (Ctrl+Shift+F12) '
      'pressed in the panel: the panel keeps the keyboard', (tester) async {
    final rpc = standardRpc()
      ..onValue('doc.new', invoiceJson(id: null))
      ..onValue('ui.prefs.set', {'values': <String, Object?>{}});
    final app = await pumpApp(
      tester,
      rpc,
      location: _journal,
      modules: withTestPanel(extra: [_prepared]),
    );
    await app.shell.docks.keyThenType(LogicalKeyboardKey.keyL, 'питання');
    await app.shell.docks.keyThenType(LogicalKeyboardKey.f12, ' далі');
    expect(app.location, startsWith(_new));
    expect(app.shell.docks.panelHasFocus, isTrue);
    await app.shell.keys.typeAtCaret('Z');
    expect(testPanelText.text, endsWith('Z'));
    expect(app.documentForm.dateInput.text, '18.03.2026');
    await app.shell.keys.escape();
    expect(app.documentForm.dateInput.hasFocus, isTrue);
  });

  testWidgets('Н1: from the journal, the key of the module and a date at once: '
      'the date replaces the prepared one, as a change of the person', (
    tester,
  ) async {
    final rpc = standardRpc()
      ..onValue('doc.new', invoiceJson(id: null))
      ..onValue('ui.prefs.set', {'values': <String, Object?>{}});
    final app = await pumpApp(
      tester,
      rpc,
      location: _journal,
      modules: withTestPanel(extra: [_prepared]),
    );
    await app.shell.docks.keyThenType(LogicalKeyboardKey.f12, '15112026');
    expect(app.location, startsWith(_new));
    final form = app.documentForm;
    expect(form.dateInput.hasFocus, isTrue);
    expect(form.dateInput.text, '15112026');
  });

  testWidgets('the form the module opened goes away (another address) while '
      'the panel holds the keyboard: typing and Esc go on, nothing asks the '
      'page that is gone', (tester) async {
    final rpc = standardRpc()
      ..onValue('doc.new', invoiceJson(id: null))
      ..onValue('ui.prefs.set', {'values': <String, Object?>{}});
    final app = await pumpApp(
      tester,
      rpc,
      location: _journal,
      modules: withTestPanel(),
    );
    await app.shell.docks.keyThenType(LogicalKeyboardKey.keyL, 'питання');
    app.container
        .read(targetOpenerProvider)
        .openDocument(
          type: 'trade.sales_invoice',
          body: {'type': 'trade.sales_invoice', 'org': orgId},
        );
    await app.screen.settle();
    expect(app.shell.docks.panelHasFocus, isTrue);
    final form = app.documentForm;
    app.router.go('/catalogs/counterparty');
    await app.screen.settle();
    // The prepared form has its own changes: the question appears, then the
    // form is gone.
    await form.leaveDialog.discard();
    expect(app.location, '/catalogs/counterparty');
    await app.screen
        .byKey(TextFieldHarness.kind, const Key('test-panel-input'))
        .tap();
    await app.shell.keys.typeAtCaret(' ще');
    expect(testPanelText.text, endsWith(' ще'));
    await app.shell.keys.escape();
    expect(app.shell.docks.panelHasFocus, isFalse);
    expect(app.location, '/catalogs/counterparty');
  });

  testWidgets('the palette over a form that opens: what is typed is its '
      'search, the form keeps its date', (tester) async {
    final gate = Completer<void>();
    final app = await pumpApp(
      tester,
      _rpc(gate),
      location: _journal,
      modules: withTestPanel(),
    );
    HarnessSettle.framesOnly();
    await app.journal.keys.send(LogicalKeyboardKey.insert);
    final palette = await app.shell.openPalette();
    await app.screen.keys.typeAtCaret('накл');
    await _open(gate, app);
    expect(palette.query.text, 'накл');
    _once(app, 'накл');
    expect(app.documentForm.dateInput.text, '15.03.2026');
  });
}
