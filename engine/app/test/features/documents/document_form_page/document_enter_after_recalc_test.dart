// In a header field, Enter moves on only after the response to the edit
// (`doc.recalculate`) when that response may show or hide the next field. For a
// payment above the debt of the contract, «Сума» makes «Ставка ПДВ авансу»
// appear only in the response. Moving on immediately would skip it (or, if its
// condition shows the field in the meantime, lose the keyboard in it when the
// response hides it). What is typed after Enter goes into the field Enter lands
// on.
import 'dart:async';
import 'dart:ui';

import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/rpc/rpc_client.dart';
import 'package:oblik/core/ui/typed_ahead.dart';
import 'package:oblik/shell/routes.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

/// The debt of the contract: a payment above it includes an advance part.
const _debt = 10700;

/// A payment: «Сума», «Ставка ПДВ авансу» shown by the server only, «Стаття
/// руху».
final _payment = <String, Object?>{
  'code': 'cash.bank_receipt',
  'label': 'Надходження на банківський рахунок',
  'labelPlural': 'Надходження на банківський рахунок',
  'module': 'cash',
  'fields': [
    {'name': 'paid', 'label': 'Сума', 'kind': 'AMOUNT'},
    {'name': 'advanceRate', 'label': 'Ставка ПДВ авансу', 'kind': 'STRING'},
    {'name': 'cashItem', 'label': 'Стаття руху', 'kind': 'STRING'},
  ],
  'tables': <Object?>[],
  'postable': true,
};

/// The server's field states for [header]: the advance rate appears only above
/// the debt.
JsonMap _states(JsonMap header) {
  final paid = num.tryParse('${header['paid'] ?? ''}') ?? 0;
  return {
    'advanceRate': {'visible': paid > _debt},
  };
}

JsonMap _doc(JsonMap header) => {
  ...invoiceJson(),
  'type': 'cash.bank_receipt',
  'header': header,
  'tables': <String, Object?>{},
  'fieldStates': _states(header),
};

void main() {
  /// Opens the payment form; when [gate] is set, the responses to its
  /// `doc.recalculate` wait for it.
  Future<(TestApp, DocumentFormHarness)> open(
    WidgetTester tester,
    Completer<void>? Function() gate, {
    bool fails = false,
  }) async {
    final rpc = standardRpc()
      ..onValue('ui.prefs.get', const <String, Object?>{})
      ..on('ui.prefs.set', (_) => null)
      ..onValue('meta.documentTypes', [salesInvoiceMeta, _payment])
      ..onValue('doc.get', _doc({'paid': null}))
      ..on('doc.recalculate', (p) async {
        final header = asJsonMap(asJsonMap(p['doc'])['header']);
        await gate()?.future;
        if (fails) {
          throw const RpcException(
            code: RpcErrorCode.businessRule,
            message: 'Сервер недоступний',
          );
        }
        return _doc(header);
      });
    final app = await pumpApp(
      tester,
      rpc,
      location: AppRoutes.document(invoiceId),
    );
    tester.view.physicalSize = const Size(1280, 700);
    await tester.pumpAndSettle();
    final form = app.documentForm;
    expect(form.field('advanceRate').exists, isFalse);
    await form.field('paid').focus();
    // A pending recalculation keeps a busy bar running.
    HarnessSettle.framesOnly();
    return (app, form);
  }

  testWidgets('«Сума» above the debt ⏎: the keyboard waits for the answer and '
      'goes into «Ставка ПДВ авансу» it shows', (tester) async {
    Completer<void>? gate;
    final (app, form) = await open(tester, () => gate);
    gate = Completer<void>();
    await app.screen.keys.typeAsTheBrowserAtOnce('16700⏎');
    expect(
      form.field('paid').hasFocus,
      isTrue,
      reason: 'the answer that may show the next field is on its way',
    );
    gate.complete();
    await app.screen.settle();
    expect(form.field('advanceRate').exists, isTrue);
    expect(form.field('advanceRate').hasFocus, isTrue);
  });

  testWidgets('«Сума» within the debt ⏎: on to «Стаття руху», the advance '
      'rate stays hidden', (tester) async {
    Completer<void>? gate;
    final (app, form) = await open(tester, () => gate);
    gate = Completer<void>();
    await app.screen.keys.typeAsTheBrowserAtOnce('10000⏎');
    gate.complete();
    await app.screen.settle();
    expect(form.field('advanceRate').exists, isFalse);
    expect(form.field('cashItem').hasFocus, isTrue);
  });

  for (final web in [true, false]) {
    testWidgets('${web ? 'the web' : 'the desktop'}: what is typed after ⏎ '
        'before the answer goes into the field the answer shows, not into '
        '«Сума»', (tester) async {
      // Sets it as dialog_typing_review_test.dart does: the web is a browser
      // with the semantics tree on; on the desktop, its text input has the
      // keyboard.
      refKeepsTypedKeys = web;
      addTearDown(() => refKeepsTypedKeys = kIsWeb);
      final hasFocus = browserTextFieldHasFocus;
      browserTextFieldHasFocus = () => true;
      addTearDown(() => browserTextFieldHasFocus = hasFocus);
      debugDefaultTargetPlatformOverride = TargetPlatform.linux;
      Completer<void>? gate;
      final (app, form) = await open(tester, () => gate);
      gate = Completer<void>();
      await app.screen.keys.typeAsTheBrowserAtOnce('16700⏎7');
      expect(form.field('paid').hasFocus, isTrue);
      gate.complete();
      await app.screen.settle();
      // The key door releases what it held a few frames after the response (its
      // `_wait`), and the busy bar of the form does not keep frames coming
      // here.
      await app.screen.settle();
      expect(form.field('advanceRate').hasFocus, isTrue);
      expect(
        [
          form.field('advanceRate').text,
          // A no-break space separates the digit groups of a number.
          form.field('paid').text.replaceAll(RegExp('[\u00a0\u202f]'), ' '),
        ],
        ['7', '16 700,00'],
      );
      debugDefaultTargetPlatformOverride = null;
    });
  }

  testWidgets('an answer at once: ⏎ goes into the field it shows; ⏎ without '
      'an edit goes on at once', (tester) async {
    final (app, form) = await open(tester, () => null);
    await app.screen.keys.typeAsTheBrowserAtOnce('16700⏎');
    expect(form.field('advanceRate').hasFocus, isTrue);
    // An Enter without an edit has nothing to wait for.
    await app.screen.keys.enterAsTheBrowser();
    expect(form.field('cashItem').hasFocus, isTrue);
  });

  /// Types the keys of a user who keeps typing while the response is late: one
  /// frame for each, with the time between them pumped on the test clock.
  Future<void> typeLate(TestApp app, WidgetTester tester, String keys) async {
    HarnessSettle.oneFrame();
    await app.screen.keys.typeAsTheBrowserAtOnce(keys);
  }

  testWidgets('an answer slower than the wait of the door: no digit typed '
      'after ⏎ goes into «Сума» — the keyboard goes on by the states it has, '
      'the late answer moves nothing', (tester) async {
    Completer<void>? gate;
    final (app, form) = await open(tester, () => gate);
    gate = Completer<void>();
    await typeLate(app, tester, '16700⏎');
    await tester.pump(const Duration(milliseconds: 500));
    // Typed while the answer is on its way: held.
    await typeLate(app, tester, '7');
    expect(form.field('paid').hasFocus, isTrue);
    // The wait ends ([TypedWhileLoading.settle]) without an answer.
    await tester.pump(TypedWhileLoading.settle);
    await tester.pump();
    await tester.pump();
    expect(form.field('cashItem').hasFocus, isTrue);
    // A key typed after the wait goes through in turn, into the same field.
    await typeLate(app, tester, '8');
    await tester.pump();
    // The response arrives at last.
    gate.complete();
    await app.screen.settle();
    expect(
      form.field('cashItem').hasFocus,
      isTrue,
      reason: 'the late answer does not move the keyboard',
    );
    expect(
      [
        form.field('cashItem').text,
        form.field('paid').text.replaceAll(RegExp('[\u00a0\u202f]'), ' '),
      ],
      ['78', '16 700,00'],
    );
    // It answered an edit typed over since (`DocumentEditor` applies the answer
    // to the last edit): the next answer shows the advance rate.
    await app.screen.keys.tab();
    await app.screen.settle();
    expect(form.field('advanceRate').exists, isTrue);
  });

  testWidgets('an answer with an error: on to the next field by the states '
      'the form has, what is typed meanwhile goes there', (tester) async {
    Completer<void>? gate;
    final (app, form) = await open(tester, () => gate, fails: true);
    gate = Completer<void>();
    await app.screen.keys.typeAsTheBrowserAtOnce('16700⏎7');
    expect(form.field('paid').hasFocus, isTrue);
    gate.complete();
    await app.screen.settle();
    await app.screen.settle();
    expect(form.field('cashItem').hasFocus, isTrue);
    expect(
      [
        form.field('cashItem').text,
        form.field('paid').text.replaceAll(RegExp('[\u00a0\u202f]'), ' '),
      ],
      ['7', '16 700,00'],
    );
  });

  // A new sick leave typed without pauses (the driver's nopause.test.js,
  // scenario 4): Enter after the number waits for the response to it, and the
  // keys typed meanwhile are passed on once it arrives, text into the text
  // fields and Enter as its key. A Space among them belongs to the check box:
  // if it toggled nothing and the replay stopped there, the «45» and «7» of the
  // fields after it would be lost.
  for (final web in [true, false]) {
    testWidgets('${web ? 'the web' : 'the desktop'}: a Space typed while ⏎ '
        'waits for the answer toggles the check box ⏎ comes to; the keys '
        'after it go on', (tester) async {
      refKeepsTypedKeys = web;
      addTearDown(() => refKeepsTypedKeys = kIsWeb);
      final hasFocus = browserTextFieldHasFocus;
      browserTextFieldHasFocus = () => true;
      addTearDown(() => browserTextFieldHasFocus = hasFocus);
      final sick = <String, Object?>{
        'code': 'payroll.sick_leave',
        'label': 'Тимчасова непрацездатність',
        'labelPlural': 'Тимчасова непрацездатність',
        'module': 'payroll',
        'fields': [
          {'name': 'certificate', 'label': 'Номер листка', 'kind': 'STRING'},
          {'name': 'note', 'label': 'Примітка', 'kind': 'STRING'},
          {
            'name': 'shortTenure',
            'label': 'Страховий стаж менше 6 місяців',
            'kind': 'BOOL',
          },
          {'name': 'tenureMonths', 'label': 'Стаж, місяців', 'kind': 'INT'},
        ],
        'tables': <Object?>[],
        'postable': true,
      };
      JsonMap sickDoc(JsonMap header) => {
        ...invoiceJson(),
        'type': 'payroll.sick_leave',
        'header': header,
        'tables': <String, Object?>{},
      };
      Completer<void>? gate;
      final told = <Object?>[];
      final rpc = standardRpc()
        ..onValue('ui.prefs.get', const <String, Object?>{})
        ..on('ui.prefs.set', (_) => null)
        ..onValue('meta.documentTypes', [salesInvoiceMeta, sick])
        ..onValue('doc.get', sickDoc({'shortTenure': false}))
        ..on('doc.recalculate', (p) async {
          final header = asJsonMap(asJsonMap(p['doc'])['header']);
          told.add(header['shortTenure']);
          await gate?.future;
          return sickDoc(header);
        });
      final app = await pumpApp(
        tester,
        rpc,
        location: AppRoutes.document(invoiceId),
      );
      tester.view.physicalSize = const Size(1280, 700);
      await tester.pumpAndSettle();
      final form = app.documentForm;
      await form.field('certificate').focus();
      HarnessSettle.framesOnly();
      gate = Completer<void>();
      await app.screen.keys.typeAsTheBrowserAtOnce('ЛН-1⏎ab⏎ ⏎45');
      expect(form.field('certificate').hasFocus, isTrue);
      final late = gate;
      gate = null;
      late.complete();
      await app.screen.settle();
      await app.screen.settle();
      await app.screen.settle();
      expect(
        [
          form.field('note').text,
          form.field('tenureMonths').hasFocus,
          form.field('tenureMonths').text,
          told.last,
        ],
        ['ab', true, '45', true],
      );
    });
  }
}
