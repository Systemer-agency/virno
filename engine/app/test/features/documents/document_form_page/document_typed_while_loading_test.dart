// Tests what is typed while a new document opens («жодна набрана цифра не
// губиться»). Until `doc.new` responds there is no field on the page, so digits
// typed right after Ins would go into the navigator of the shell. The page
// spinner keeps them (`TypedWhileLoading`, core/ui/typed_ahead.dart) for the
// date that the form focuses itself, where they replace the suggested date.
import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/rpc/rpc_exception.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/core/ui/typed_ahead.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';
import 'document_header_harness.dart';

const _journal = '/documents?type=trade.sales_invoice';
const _new = '/documents/new/trade.sales_invoice';

/// `doc.new` answers when [gate] opens.
FakeRpc _rpc(Completer<void> gate) => standardRpc()
  ..onValue('doc.list', page([invoiceJson()]))
  ..onValue('ui.prefs.set', {'values': <String, Object?>{}})
  ..on('doc.new', (_) async {
    await gate.future;
    return invoiceJson(id: null);
  });

/// Opens the journal, then a new document by Ins (with [byAddress], by its
/// address), and leaves it loading: the spinner turns, and the actions pump
/// frames only.
Future<TestApp> _loading(
  WidgetTester tester,
  FakeRpc rpc, {
  bool byAddress = false,
}) async {
  final app = await pumpApp(tester, rpc, location: _journal);
  HarnessSettle.framesOnly();
  if (byAddress) {
    app.router.go(_new);
    await app.screen.settle();
  } else {
    await app.journal.keys.insertRow();
  }
  expect(app.location, _new);
  expect(app.screen, showsTextContaining('Відкриття документа'));
  return app;
}

Future<void> _open(Completer<void> gate, TestApp app) async {
  gate.complete();
  HarnessSettle.reset();
  await app.screen.settle();
}

void main() {
  testWidgets('the answer comes while the page slides in: the form is built '
      'once the page has come in, and what is typed meanwhile goes into its '
      'date', (tester) async {
    final gate = Completer<void>()..complete();
    final app = await pumpApp(tester, _rpc(gate), location: _journal);
    // One frame per action: the test pumps the time of the motion itself.
    HarnessSettle.oneFrame();
    await app.journal.keys.insertRow();
    await tester.pump(DsDuration.pageOpen ~/ 2);
    expect(app.location, _new);
    // `doc.new` has answered; the page is still on its way.
    expect(app.screen, showsTextContaining('Відкриття документа'));
    await app.screen.keys.typeKeys('15112026', settle: false);
    HarnessSettle.reset();
    await app.screen.settle();
    final form = app.documentForm;
    expect(form.dateInput.hasFocus, isTrue);
    expect(form.dateInput.text, '15112026');
  });

  testWidgets('Ins in the journal and a date at once: the date of the new '
      'document is the typed one', (tester) async {
    final gate = Completer<void>();
    final app = await _loading(tester, _rpc(gate));
    await app.screen.keys.typeKeys('15112026');
    await _open(gate, app);
    final form = app.documentForm;
    expect(form.dateInput.hasFocus, isTrue);
    expect(form.dateInput.text, '15112026');
    await form.dateInput.commit();
    expect(form.dateInput.text, '15.11.2026');
    // The journal under the form got none of it.
    expect(app.screen, hidesTextContaining('15112026'));
  });

  testWidgets('Ins and the date with no frame between: the digits typed '
      'before the new page is there wait for it too', (tester) async {
    final gate = Completer<void>();
    final app = await pumpApp(tester, _rpc(gate), location: _journal);
    HarnessSettle.framesOnly();
    await app.journal.keys.send(LogicalKeyboardKey.insert);
    await app.screen.keys.typeKeys('15112026', settle: false);
    await app.screen.settle();
    expect(app.location, _new);
    await _open(gate, app);
    expect(app.documentForm.dateInput.hasFocus, isTrue);
    expect(app.documentForm.dateInput.text, '15112026');
  });

  testWidgets('what was typed in the journal before Ins is not the form\'s: '
      'the key that opens it starts anew', (tester) async {
    final gate = Completer<void>();
    final app = await pumpApp(tester, _rpc(gate), location: _journal);
    HarnessSettle.framesOnly();
    await app.screen.keys.typeKeys('99', settle: false);
    await app.journal.keys.send(LogicalKeyboardKey.insert);
    await app.screen.settle();
    await _open(gate, app);
    expect(app.documentForm.dateInput.hasFocus, isTrue);
    expect(app.documentForm.dateInput.text, isNot(contains('99')));
  });

  testWidgets('by its address from another section: the journal under the '
      'form loads too, the typed is the form\'s', (tester) async {
    final gate = Completer<void>();
    final rpc = _rpc(gate)
      ..on('doc.list', (_) async {
        await gate.future;
        return page([invoiceJson()]);
      });
    final app = await pumpApp(tester, rpc, location: '/catalogs/counterparty');
    HarnessSettle.framesOnly();
    app.router.go(_new);
    await app.screen.settle();
    await app.screen.keys.typeKeys('15112026', settle: false);
    await app.screen.settle();
    await _open(gate, app);
    expect(app.documentForm.dateInput.hasFocus, isTrue);
    expect(app.documentForm.dateInput.text, '15112026');
  });

  testWidgets('by its address: the same; Backspace while loading takes the '
      'last character back', (tester) async {
    final gate = Completer<void>();
    final app = await _loading(tester, _rpc(gate), byAddress: true);
    await app.screen.keys.typeKeys('151120277');
    await app.screen.keys.press(LogicalKeyboardKey.backspace);
    await app.screen.keys.press(LogicalKeyboardKey.backspace);
    await app.screen.keys.typeKeys('6');
    await _open(gate, app);
    expect(app.documentForm.dateInput.text, '15112026');
  });

  // «Ins, 15112026, Enter, Альфа», typed without a pause as someone coming from
  // BAS would: the date, the next field, its search. The Enter must not go to
  // the journal under the form and open its row.
  for (var i = 1; i <= 10; i++) {
    testWidgets('Ins, the date, Enter and a name with no frame between '
        '($i of 10): the date, then «Покупець» with its search; the journal '
        'under the form gets none of it', (tester) async {
      final gate = Completer<void>();
      final rpc = _rpc(gate);
      final app = await pumpApp(tester, rpc, location: _journal);
      HarnessSettle.framesOnly();
      await app.journal.keys.send(LogicalKeyboardKey.insert);
      await app.screen.keys.typeKeys('15112026', settle: false);
      await app.screen.keys.send(LogicalKeyboardKey.enter);
      await app.screen.keys.typeKeys('Альфа', settle: false);
      await app.screen.settle();
      await _open(gate, app);
      expect(app.location, _new);
      expect(rpc.count('doc.get'), 0, reason: 'no row of the journal opened');
      final form = app.documentForm;
      expect(form.dateInput.text, '15.11.2026');
      expect(form.field('counterparty').hasFocus, isTrue);
      expect(form.field('counterparty').text, 'Альфа');
    });
  }

  testWidgets('Enter while the form loads does not open the row of the '
      'journal under it', (tester) async {
    final gate = Completer<void>();
    final rpc = _rpc(gate);
    final app = await _loading(tester, rpc);
    await app.screen.keys.enter();
    await app.screen.keys.enter();
    expect(app.location, _new);
    expect(rpc.count('doc.get'), 0);
    await _open(gate, app);
    expect(app.location, _new);
    expect(rpc.count('doc.get'), 0);
  });

  testWidgets('an action while loading (Ctrl+S) is never done from what was '
      'kept, and what is typed after it is not kept', (tester) async {
    final gate = Completer<void>();
    final rpc = _rpc(gate);
    final app = await _loading(tester, rpc);
    await app.screen.keys.typeKeys('15');
    await app.screen.keys.ctrl(LogicalKeyboardKey.keyS);
    await app.screen.keys.typeKeys('11');
    await _open(gate, app);
    final form = app.documentForm;
    expect(rpc.count('doc.save'), 0);
    expect(form.dateInput.hasFocus, isTrue);
    expect(form.dateInput.text, '15');
  });

  // Otherwise the action and what was typed after it would be dropped silently,
  // and the user would not know that Ctrl+S had not saved.
  testWidgets('an action while loading: the person is told it was not done '
      'and what is typed after it is not kept', (tester) async {
    final gate = Completer<void>();
    final rpc = _rpc(gate);
    final app = await _loading(tester, rpc);
    await app.screen.keys.typeKeys('15');
    await app.screen.keys.ctrl(LogicalKeyboardKey.keyS);
    expect(
      app.screen,
      showsTextContaining('Ctrl+S не виконано: сторінка ще відкривалася'),
    );
    await _open(gate, app);
    expect(rpc.count('doc.save'), 0);
    expect(app.documentForm.dateInput.text, '15');
  });

  testWidgets('Ins, digits and Ctrl+S with no frame between: the notice '
      'names Ctrl+S as pressed, though the door gave it on later', (
    tester,
  ) async {
    final gate = Completer<void>();
    final rpc = _rpc(gate);
    final app = await pumpApp(tester, rpc, location: _journal);
    HarnessSettle.framesOnly();
    await app.journal.keys.send(LogicalKeyboardKey.insert);
    await app.screen.keys.typeKeys('1511', settle: false);
    await app.screen.keys.down(LogicalKeyboardKey.controlLeft);
    await app.screen.keys.send(LogicalKeyboardKey.keyS);
    await app.screen.keys.up(LogicalKeyboardKey.controlLeft);
    await app.screen.keys.typeKeys('2026', settle: false);
    await app.screen.settle();
    expect(
      app.screen,
      showsTextContaining('Ctrl+S не виконано: сторінка ще відкривалася'),
    );
    await _open(gate, app);
    expect(rpc.count('doc.save'), 0);
    expect(app.documentForm.dateInput.text, '1511');
  });

  // The notice is given only for an action that was really dropped: a shortcut
  // pressed while loading goes through, and Ctrl+S pressed once the form is
  // there is carried out.
  testWidgets('a shortcut while loading and Ctrl+S once the form is there: '
      'no notice that a key was not done', (tester) async {
    final gate = Completer<void>();
    final rpc = _rpc(gate)..onValue('doc.save', invoiceJson());
    final app = await _loading(tester, rpc);
    await app.screen.keys.typeKeys('15');
    await app.screen.keys.ctrl(LogicalKeyboardKey.keyK);
    expect(app.screen, hidesTextContaining('не виконано'));
    await app.screen.keys.send(LogicalKeyboardKey.escape);
    await _open(gate, app);
    final form = app.documentForm;
    expect(form.dateInput.hasFocus, isTrue);
    await app.screen.keys.ctrl(LogicalKeyboardKey.keyS);
    expect(rpc.count('doc.save'), 1);
    expect(app.screen, hidesTextContaining('не виконано'));
  });

  testWidgets('Esc while loading closes the form; nothing typed goes '
      'anywhere', (tester) async {
    final gate = Completer<void>();
    final app = await _loading(tester, _rpc(gate));
    await app.screen.keys.typeKeys('1511');
    await app.screen.keys.escape();
    expect(app.location, _journal);
    await _open(gate, app);
    expect(app.location, _journal);
    expect(app.screen, hidesTextContaining('1511'));
    expect(app.journal.searchField.text, '');
  });

  testWidgets('the form failed to load: nothing typed fires anywhere', (
    tester,
  ) async {
    final gate = Completer<void>();
    var calls = 0;
    final rpc = _rpc(gate)
      ..on('doc.new', (_) async {
        await gate.future;
        if (calls++ == 0) {
          throw const RpcException(code: -32000, message: 'Сервер недоступний');
        }
        return invoiceJson(id: null);
      });
    final app = await _loading(tester, rpc, byAddress: true);
    await app.screen.keys.typeKeys('15112026');
    await _open(gate, app);
    expect(app.documentForm.loadError, isShown);
    expect(app.screen, hidesTextContaining('15112026'));
    // Retried: the date is the suggested one.
    await app.documentForm.loadError.retry();
    expect(app.documentForm.dateInput.text, isNot(contains('1511')));
  });

  testWidgets('another page before the form is there: the typed does not '
      'move with it', (tester) async {
    final gate = Completer<void>();
    final app = await _loading(tester, _rpc(gate));
    await app.screen.keys.typeKeys('1511');
    app.router.go('/documents?type=trade.purchase_invoice');
    await app.screen.settle();
    await _open(gate, app);
    expect(app.screen, hidesTextContaining('1511'));
    expect(app.journal.searchField.text, '');
  });

  // The second cause: the date selected itself one frame after the
  // focus; the digits typed in that frame went after the suggested date
  // («27.11.20262026»).
  testWidgets('typed right after the focus, before the next frame: the '
      'digits replace the suggested date', (tester) async {
    final gate = Completer<void>();
    final app = await _loading(tester, _rpc(gate), byAddress: true);
    gate.complete();
    // Pumps the response, the form and its autofocus, and no more frames.
    for (var i = 0; i < 3; i++) {
      await tester.pump();
      if (app.documentForm.exists && app.documentForm.dateInput.hasFocus) {
        break;
      }
    }
    final form = app.documentForm;
    expect(form.dateInput.hasFocus, isTrue);
    await app.screen.keys.typeAtCaret('1511', settle: false);
    await app.screen.settle();
    await app.screen.keys.typeAtCaret('2026');
    expect(form.dateInput.text, '15112026');
  });

  // The same happens on the web, where a key that arrives before the browser
  // has moved its text input brings no text. A driver run of «Ins,
  // 15112026⏎Смак» can seem to keep the keyboard in the date, but that is the
  // driver reading the date: `field().value()` focuses its input and brings the
  // keyboard back there.
  for (final browserInDate in [false, true]) {
    testWidgets('on the web, Ins, the date, Enter and a name with no frame '
        'between: the date, then «Покупець» with its search (the browser\'s '
        'input ${browserInDate ? 'is the date\'s' : 'is elsewhere'})', (
      tester,
    ) async {
      refKeepsTypedKeys = true;
      final hasFocus = browserTextFieldHasFocus;
      final focusedId = browserFocusedFieldId;
      browserTextFieldHasFocus = () => browserInDate;
      browserFocusedFieldId = () => browserInDate ? 'field:date' : null;
      addTearDown(() {
        refKeepsTypedKeys = kIsWeb;
        browserTextFieldHasFocus = hasFocus;
        browserFocusedFieldId = focusedId;
      });
      final rpc = standardRpc()
        ..onValue('doc.list', page([invoiceJson()]))
        ..onValue('ui.prefs.set', {'values': <String, Object?>{}})
        ..onValue('doc.new', invoiceJson(id: null));
      final app = await pumpApp(tester, rpc, location: _journal);
      HarnessSettle.framesOnly();
      await app.journal.keys.send(LogicalKeyboardKey.insert);
      await app.screen.keys.typeKeys('15112026', settle: false);
      await app.screen.keys.send(LogicalKeyboardKey.enter);
      await app.screen.keys.typeKeys('Смак', settle: false);
      HarnessSettle.reset();
      await app.screen.settle();
      expect(app.location, _new);
      expect(rpc.count('doc.get'), 0, reason: 'no row of the journal opened');
      final form = app.documentForm;
      expect(form.field('counterparty').hasFocus, isTrue);
      expect(form.field('counterparty').text, 'Смак');
      expect(form.dateInput.text, '15.11.2026');
    });
  }

  // Keys typed while the kept ones are being given (one step per frame) join
  // the queue. Otherwise «Ins, 15112026⏎Смак» at 20 ms a key on a busy machine
  // could keep «Сма», «С» or «», because those keys would go to the date that
  // the form had focused, which takes no letters.
  testWidgets('on the web, keys typed while the kept ones are being given '
      'join them: «Ins, 15112026⏎С» while loading, «мак» a frame each after '
      'the form is there', (tester) async {
    refKeepsTypedKeys = true;
    final hasFocus = browserTextFieldHasFocus;
    browserTextFieldHasFocus = () => false;
    addTearDown(() {
      refKeepsTypedKeys = kIsWeb;
      browserTextFieldHasFocus = hasFocus;
    });
    final gate = Completer<void>();
    final rpc = _rpc(gate);
    final app = await pumpApp(tester, rpc, location: _journal);
    HarnessSettle.framesOnly();
    await app.journal.keys.send(LogicalKeyboardKey.insert);
    await app.screen.keys.typeKeys('15112026', settle: false);
    await app.screen.keys.send(LogicalKeyboardKey.enter);
    await app.screen.keys.typeKeys('С', settle: false);
    await app.screen.settle();
    gate.complete();
    // Pumps the response, the form and its autofocus, and no more frames.
    for (var i = 0; i < 5; i++) {
      await app.screen.pump();
      if (app.documentForm.exists && app.documentForm.dateInput.hasFocus) {
        break;
      }
    }
    expect(app.documentForm.dateInput.hasFocus, isTrue);
    for (final ch in 'мак'.split('')) {
      await app.screen.keys.typeKeys(ch, settle: false);
      await app.screen.pump();
    }
    HarnessSettle.reset();
    await app.screen.settle();
    final form = app.documentForm;
    expect(form.dateInput.text, '15.11.2026');
    expect(form.field('counterparty').hasFocus, isTrue);
    expect(form.field('counterparty').text, 'Смак');
  });
}
