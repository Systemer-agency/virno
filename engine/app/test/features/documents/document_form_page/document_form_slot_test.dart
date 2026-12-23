// Tests the slot `documentForm`: the generic form shows what the client modules
// add, each part in its own place in the form, in the order of the additions:
// those for every type first, then those for the type, each in the order of the
// modules (`lib/modules.dart`). The modules here are made up for the test;
// test/features/documents/document_slots_test.dart pins what the real ones add.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/modules/client_module.dart';
import 'package:oblik/core/ui/actions/app_action.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/features/documents/document_extensions.dart';
import 'package:oblik/features/documents/document_slots.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

/// Every part of an extension, labelled [name].
DocumentExtension _ext(String name) => DocumentExtension(
  actions: (_) => [
    AppAction(id: 'test-$name', label: 'Дія $name', run: () async => null),
  ],
  statusBanner: (_) =>
      NoticeBanner(tone: StatusTone.neutral, strip: true, text: 'Стан $name'),
  banner: (_) =>
      NoticeBanner(tone: StatusTone.neutral, strip: true, text: 'Смуга $name'),
  wrap: (_, body) => KeyedSubtree(key: Key('wrap-$name'), child: body),
  menu: (_) => [
    DocumentMenuEntry(
      id: 'menu-$name',
      label: 'Пункт $name',
      icon: Icons.extension_outlined,
      onPressed: () {},
    ),
  ],
);

/// Module A is for the invoice, B for the invoice, C for every type; the
/// modules come in the order A, B, C.
final _modules = [
  ClientModule(
    'test_a',
    label: 'A',
    contributes: [documentForm.on('trade.sales_invoice', _ext('A'))],
  ),
  ClientModule(
    'test_b',
    label: 'B',
    contributes: [documentForm.on('trade.sales_invoice', _ext('B'))],
  ),
  ClientModule(
    'test_c',
    label: 'C',
    contributes: [documentForm.add(_ext('C'))],
  ),
];

FakeRpc _rpc() => standardRpc()..onValue('doc.get', invoiceJson());

List<String> _ordered(List<String> all, String prefix) => [
  for (final t in all)
    if (t.startsWith(prefix)) t,
];

void main() {
  testWidgets('the buttons, strips and menu entries of the additions come in '
      'their order: for every type first, then by the modules', (tester) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: '/documents/$invoiceId',
      modules: _modules,
    );
    final form = app.documentForm;
    expect(_ordered(form.toolbarLabels, 'Дія '), ['Дія C', 'Дія A', 'Дія B']);
    // The buttons from the additions appear before «Провести ▾».
    final labels = form.toolbarLabels;
    expect(labels.indexOf('Дія B'), lessThan(labels.indexOf('Провести')));
    // The status strips come before the other strips.
    expect(
      [
        for (final t in form.bannerTexts)
          if (t.startsWith('Стан ') || t.startsWith('Смуга ')) t,
      ],
      ['Стан C', 'Стан A', 'Стан B', 'Смуга C', 'Смуга A', 'Смуга B'],
    );
    final menu = await form.openMore();
    final entries = menu.labels;
    expect(_ordered(entries, 'Пункт '), ['Пункт C', 'Пункт A', 'Пункт B']);
    expect(
      entries.indexOf('Пункт C'),
      greaterThan(
        entries.indexWhere((l) => l.startsWith('Ввести на підставі')),
      ),
    );
    expect(
      entries.indexOf('Пункт B'),
      lessThan(entries.indexOf('Довідка про документ (F1)')),
    );
  });

  testWidgets('the wraps nest: the first addition innermost', (tester) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: '/documents/$invoiceId',
      modules: _modules,
    );
    final form = app.documentForm;
    final outer = form.byKey(WidgetHarness.kind, const Key('wrap-B'));
    expect(outer, isShown);
    expect(outer.byKey(WidgetHarness.kind, const Key('wrap-A')), isShown);
    final a = form.byKey(WidgetHarness.kind, const Key('wrap-A'));
    expect(a.byKey(WidgetHarness.kind, const Key('wrap-C')), isShown);
    // The fields are inside every wrap.
    expect(a.byKey(WidgetHarness.kind, const Key('wrap-B')), isNotShown);
  });

  testWidgets('a type no module adds to is the plain form', (tester) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: '/documents/$invoiceId',
      modules: [
        ClientModule(
          'test_a',
          label: 'A',
          contributes: [documentForm.on('purchase_invoice', _ext('A'))],
        ),
      ],
    );
    final form = app.documentForm;
    expect(form.mainButton, isShown);
    expect(form.toolbarLabels.where((l) => l.startsWith('Дія ')), isEmpty);
    expect(form.bannerTexts.where((t) => t.startsWith('Стан ')), isEmpty);
    expect(form.byKey(WidgetHarness.kind, const Key('wrap-A')), isNotShown);
  });
}
