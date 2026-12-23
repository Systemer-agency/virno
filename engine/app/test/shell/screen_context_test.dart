// The screen context for modules (`screenContextProvider`): the address, the
// open object with the form as typed and the last failed call, all read from
// the router and the bug report diagnostics; nothing is collected separately.
import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/diagnostics/client_diagnostics.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/rpc/rpc_exception.dart';
import 'package:oblik/shell/routes.dart';
import 'package:oblik/shell/screen_context.dart';

import 'package:oblik/features/auth/auth_controller.dart';

import '../harness_core/harness.dart';
import '../support/fake_rpc.dart';
import '../support/fixtures.dart';
import '../support/fixtures_auth.dart';
import '../support/test_app.dart';

/// What a module heard: the screen it read at each change, as
/// `<address> <kind>:<type> <state>`.
final class _Heard {
  _Heard(this.reader) {
    reader.changes.addListener(_listener);
  }

  final ScreenContextReader reader;
  final screens = <String>[];

  void _listener() {
    final s = reader.read();
    final o = s.object;
    screens.add(
      [
        s.location.toString(),
        if (o != null) '${o.kind.name}:${o.type}',
        if (o != null && o.unsaved) 'unsaved',
        if (o != null && o.posted) 'posted',
        if (o != null && o.deletionMark) 'deletionMark',
        if (o?.version case final v?) 'v$v',
        if (s.lastError case final e?) 'error:${e.method}',
      ].join(' '),
    );
  }

  void stop() => reader.changes.removeListener(_listener);
}

_Heard _listen(TestApp app) {
  final heard = _Heard(app.container.read(screenContextProvider));
  addTearDown(heard.stop);
  return heard;
}

void main() {
  setUp(ClientDiagnostics.instance.clear);
  tearDown(ClientDiagnostics.instance.clear);

  testWidgets('a new document: the address, its type, the form as typed and '
      'not saved', (tester) async {
    final rpc = standardRpc()..onValue('doc.new', invoiceJson(id: null));
    final app = await pumpApp(
      tester,
      rpc,
      location: '/documents/new/trade.sales_invoice',
    );
    await app.documentForm.comment.focus();
    await app.documentForm.comment.typeText('Доставка завтра');
    final screen = app.container.read(screenContextProvider).read();
    expect(screen.location.toString(), '/documents/new/trade.sales_invoice');
    final object = screen.object!;
    expect(object.kind, ScreenObjectKind.document);
    expect(object.type, 'trade.sales_invoice');
    // The id `doc.new` gave the draft, which was never saved (version 0).
    expect(object.id, draftId);
    expect(object.body!['version'], 0);
    expect(object.unsaved, isTrue);
    expect(object.body!['comment'], 'Доставка завтра');
    expect(object.body!.containsKey('unsavedChanges'), isFalse);
    expect(object.title, contains('(новий)'));
    expect(screen.toJson()['object'], containsPair('kind', 'document'));
  });

  testWidgets('a saved document: its id; nothing typed — not unsaved', (
    tester,
  ) async {
    final rpc = standardRpc()..onValue('doc.get', invoiceJson());
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    expect(app.documentForm.exists, isTrue);
    final object = app.container.read(screenContextProvider).read().object!;
    expect(object.id, invoiceId);
    expect(object.unsaved, isFalse);
  });

  testWidgets('a journal: its address with the query, no object', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      standardRpc(),
      location: '/documents?type=trade.sales_invoice',
    );
    final screen = app.container.read(screenContextProvider).read();
    expect(screen.location.toString(), '/documents?type=trade.sales_invoice');
    expect(screen.object, isNull);
  });

  // The page on top is the one the user sees: a form pushed over a journal (the
  // way a document opens from a list, or with an initial body from a module,
  // `TargetOpener.openDocument`) gives the address, not the journal under it.
  // Otherwise the pushed form would have the address of the journal, and the
  // module could not recognize its own prepared form by `?draft=`.
  testWidgets('a page pushed over another: the address of the page on top', (
    tester,
  ) async {
    final rpc = standardRpc()..onValue('doc.new', invoiceJson(id: null));
    final app = await pumpApp(
      tester,
      rpc,
      location: '/documents?type=trade.sales_invoice',
    );
    unawaited(app.router.push('/documents/new/trade.sales_invoice?draft=k1'));
    await app.screen.settle();
    expect(app.documentForm.exists, isTrue);
    final screen = app.container.read(screenContextProvider).read();
    expect(
      screen.location.toString(),
      '/documents/new/trade.sales_invoice?draft=k1',
    );
    expect(screen.object!.type, 'trade.sales_invoice');
  });

  testWidgets('a server that keeps no preferences of the look: its refusal '
      'is not the last refusal of the program', (tester) async {
    const refused = RpcException(
      code: RpcErrorCode.methodNotFound,
      message: 'Налаштування вигляду зберігаються лише в цьому браузері',
    );
    final rpc = standardRpc()
      ..diagnostics = ClientDiagnostics.instance
      ..onError('ui.prefs.get', refused)
      ..onError('ui.prefs.set', refused);
    final app = await pumpApp(tester, rpc);
    expect(rpc.count('ui.prefs.get'), greaterThan(0));
    await expectLater(
      rpc.call('ui.prefs.set', {'values': <String, Object?>{}}),
      throwsA(anything),
    );
    expect(app.container.read(screenContextProvider).read().lastError, isNull);
  });

  testWidgets('the last failed call, without the polling of the client', (
    tester,
  ) async {
    final rpc = standardRpc()
      ..diagnostics = ClientDiagnostics.instance
      ..onError(
        'doc.post',
        const RpcException(code: 1002, message: 'Немає залишку товару'),
      );
    final app = await pumpApp(tester, rpc);
    expect(app.container.read(screenContextProvider).read().lastError, isNull);
    await expectLater(rpc.call('doc.post', {'id': 'x'}), throwsA(anything));
    ClientDiagnostics.instance.recordCall(
      method: 'changes.since',
      params: const {},
      startedAt: DateTime.now(),
      duration: Duration.zero,
      errorMessage: 'Немає з’єднання з сервером',
    );
    final error = app.container.read(screenContextProvider).read().lastError!;
    expect(error.method, 'doc.post');
    expect(error.code, 1002);
    expect(error.message, 'Немає залишку товару');
  });

  test('a report: its code and parameters, no body', () {
    final object = ScreenObject.ofPage(
      const PageContext(
        kind: 'report',
        title: 'Оборотно-сальдова відомість',
        data: {
          'code': 'trial_balance',
          'params': {'from': '2026-03-01', 'to': '2026-03-31'},
          'drillDepth': 0,
        },
      ),
    )!;
    expect(object.kind, ScreenObjectKind.report);
    expect(object.type, 'trial_balance');
    expect(object.params, {'from': '2026-03-01', 'to': '2026-03-31'});
    expect(object.body, isNull);
  });

  test('a catalog element: its catalog, id and card as typed', () {
    final object = ScreenObject.ofPage(
      const PageContext(
        kind: 'catalogItem',
        title: 'Контрагенти: ТОВ «Альфа»',
        data: {
          'type': 'counterparty',
          'id': 'cp-1',
          'name': 'ТОВ «Альфа»',
          'unsavedChanges': true,
        },
      ),
    )!;
    expect(object.kind, ScreenObjectKind.catalogItem);
    expect(object.type, 'counterparty');
    expect(object.id, 'cp-1');
    expect(object.unsaved, isTrue);
    expect(object.body, {
      'type': 'counterparty',
      'id': 'cp-1',
      'name': 'ТОВ «Альфа»',
    });
  });

  test('a page of an unknown kind is no object', () {
    expect(
      ScreenObject.ofPage(const PageContext(kind: 'error', title: 'x')),
      isNull,
    );
  });

  group('changes: a module hears when to read the screen again', () {
    JsonMap saved(Object? p, {int version = 2}) => {
      ...asJsonMap(asJsonMap(p)['doc']),
      'version': version,
    };

    testWidgets('a form over a journal: the address, then the document once '
        'it is loaded; the journal again when it closes', (tester) async {
      final rpc = standardRpc()..onValue('doc.get', invoiceJson());
      final app = await pumpApp(
        tester,
        rpc,
        location: '/documents?type=trade.sales_invoice',
      );
      final heard = _listen(app);
      unawaited(app.router.push('/documents/$invoiceId'));
      await app.screen.settle();
      expect(app.documentForm.exists, isTrue);
      expect(
        heard.screens.last,
        '/documents/$invoiceId document:'
        'trade.sales_invoice v3',
      );
      expect(
        heard.screens.length,
        lessThanOrEqualTo(2),
        reason: 'the address and the object, never a frame each',
      );
      heard.screens.clear();
      app.router.pop();
      await app.screen.settle();
      expect(heard.screens, ['/documents?type=trade.sales_invoice']);
    });

    testWidgets('typing: once when the form gets its first unsaved change, '
        'not on each key; a save — once more', (tester) async {
      final rpc = standardRpc()
        ..onValue('doc.get', invoiceJson())
        ..on('doc.save', (p) => saved(p, version: 4));
      final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
      final heard = _listen(app);
      final form = app.documentForm;
      await form.comment.focus();
      await form.comment.typeText('Доставка');
      await form.comment.typeText('Доставка завтра');
      expect(heard.screens, [
        '/documents/$invoiceId document:trade.sales_invoice unsaved v3',
      ]);
      await form.save();
      expect(heard.screens, [
        '/documents/$invoiceId document:trade.sales_invoice unsaved v3',
        '/documents/$invoiceId document:trade.sales_invoice v4',
      ]);
      // What is typed is read when it is needed.
      expect(heard.reader.read().object!.body!['comment'], 'Доставка завтра');
    });

    testWidgets('a mark for deletion is a change of the state', (tester) async {
      final rpc = standardRpc()
        ..onValue('doc.get', invoiceJson(status: 'POSTED'))
        ..onValue('doc.markDeleted', {
          ...invoiceJson(),
          'deletionMark': true,
          'version': 4,
        });
      final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
      expect(
        app.container.read(screenContextProvider).read().object!.posted,
        isTrue,
      );
      final heard = _listen(app);
      await app.documentForm.toggleDeletionMark();
      expect(heard.screens, isEmpty, reason: 'a question is no change');
      await app.screen.confirmDialog.confirm();
      expect(heard.screens, [
        '/documents/$invoiceId document:trade.sales_invoice deletionMark v4',
      ]);
    });

    // The shared adapter (`ValidationErrors`) reads the messages, so a LIVR 3
    // message with only a pointer has its path too.
    testWidgets('a refusal of the server: the method, the code, the kind and '
        'the messages of the fields with their paths', (tester) async {
      final rpc = standardRpc()
        ..diagnostics = ClientDiagnostics.instance
        ..onValue('doc.get', invoiceJson())
        ..onError(
          'doc.save',
          const RpcException(
            code: RpcErrorCode.validation,
            message: 'Перевірте заповнення полів',
            data: {
              'kind': 'VALIDATION',
              'messages': [
                {
                  'field': 'header.counterparty',
                  'message': 'Не заповнено поле «Контрагент»',
                },
                // LIVR 3: a pointer, no path
                {
                  'pointer': '/tables/goods/1/qty',
                  'code': 'REQUIRED',
                  'message': 'Не заповнено поле «Кількість»',
                },
                {'message': 'Документ без рядків'},
              ],
            },
          ),
        );
      final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
      final heard = _listen(app);
      await app.documentForm.save();
      expect(heard.screens, [
        '/documents/$invoiceId document:trade.sales_invoice v3 '
            'error:doc.save',
      ]);
      final error = heard.reader.read().lastError!;
      expect(error.code, RpcErrorCode.validation);
      expect(error.kind, 'VALIDATION');
      expect(error.message, 'Перевірте заповнення полів');
      expect(error.fields.map((f) => f.fieldPath), [
        'header.counterparty',
        'tables.goods[1].qty',
        null,
      ]);
      expect(error.toJson()['fields'], [
        {
          'field': 'header.counterparty',
          'message': 'Не заповнено поле «Контрагент»',
        },
        {
          'field': 'tables.goods[1].qty',
          'pointer': '/tables/goods/1/qty',
          'code': 'REQUIRED',
          'message': 'Не заповнено поле «Кількість»',
        },
        {'message': 'Документ без рядків'},
      ]);
    });

    testWidgets('«Провести» keeps the form open: the document is posted', (
      tester,
    ) async {
      final rpc = standardRpc()
        ..onValue('doc.get', invoiceJson())
        ..on('doc.save', (p) => {...saved(p, version: 4), 'status': 'POSTED'});
      final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
      final heard = _listen(app);
      await app.documentForm.postAndStay();
      expect(app.documentForm.exists, isTrue);
      expect(heard.screens, [
        '/documents/$invoiceId document:trade.sales_invoice posted v4',
      ]);
    });

    testWidgets('Ctrl+Enter posts and closes: the screen without the form', (
      tester,
    ) async {
      final rpc = standardRpc()
        ..onValue('doc.get', invoiceJson())
        ..on('doc.save', (p) => {...saved(p, version: 4), 'status': 'POSTED'});
      final app = await pumpApp(
        tester,
        rpc,
        location: '/documents?type=trade.sales_invoice',
      );
      unawaited(app.router.push('/documents/$invoiceId'));
      await app.screen.settle();
      final heard = _listen(app);
      await app.documentForm.post();
      expect(app.documentForm.exists, isFalse);
      expect(heard.screens.last, '/documents?type=trade.sales_invoice');
    });

    // `CatalogItem.toJson` is what `catalog.save` sends, without the deletion
    // mark; the card passes the mark to the screen context itself.
    testWidgets('a card of an element marked for deletion: the mark and the '
        'version', (tester) async {
      final marked = {...counterparties.first, 'deletionMark': true};
      final rpc = standardRpc()
        ..onValue('ui.prefs.get', const <String, Object?>{})
        ..on('ui.prefs.set', (_) => null)
        ..on(
          'choice.links.calculate',
          (_) => {'changes': <Object?>[], 'notices': <Object?>[]},
        )
        ..onValue('catalog.get', {...marked, 'version': 3});
      final app = await pumpApp(
        tester,
        rpc,
        location: AppRoutes.catalog('counterparty'),
      );
      unawaited(
        app.router.push(AppRoutes.catalogItem('counterparty', alphaId)),
      );
      await app.screen.settle();
      final object = app.container.read(screenContextProvider).read().object!;
      expect(object.kind, ScreenObjectKind.catalogItem);
      expect(object.id, alphaId);
      expect(object.deletionMark, isTrue);
      expect(object.version, 3);
    });

    testWidgets('nobody listens — nothing is watched; a listener that throws '
        'does not keep the news from the others', (tester) async {
      final rpc = standardRpc()..onValue('doc.get', invoiceJson());
      final app = await pumpApp(
        tester,
        rpc,
        location: '/documents?type=trade.sales_invoice',
      );
      unawaited(app.router.push('/documents/$invoiceId'));
      await app.screen.settle();
      final reader = app.container.read(screenContextProvider);
      void throws() => throw StateError('a module failed');
      reader.changes.addListener(throws);
      addTearDown(() => reader.changes.removeListener(throws));
      final heard = _listen(app);
      app.router.pop();
      await app.screen.settle();
      expect(tester.takeException(), isA<StateError>());
      expect(heard.screens, ['/documents?type=trade.sales_invoice']);
      heard.stop();
      reader.changes.removeListener(throws);
      heard.screens.clear();
      unawaited(app.router.push('/documents/$invoiceId'));
      await app.screen.settle();
      expect(heard.screens, isEmpty);
    });
  });

  // The rejections of the program belong to the session in which they occurred.
  // Another user in the same tab must not see «Чому програма відмовила?» about
  // them, nor send their text with a question as the context of their screen.
  group('the session of the window', () {
    const refusal = RpcException(
      code: 1002,
      message: 'Недостатньо залишку: Кава в зернах смажена',
    );

    /// Олег is signed in; his `doc.post` is refused, and his `test.slow`
    /// waits for [late] and then meets the end of his session.
    Future<(TestApp, FakeRpc)> pumpOleg(
      WidgetTester tester,
      Completer<void> late,
    ) async {
      final rpc = withAuth(standardRpc(), signedIn: olegId)
        ..diagnostics = ClientDiagnostics.instance
        ..onError('doc.post', refusal)
        ..on('test.slow', (_) async {
          await late.future;
          throw const RpcException(
            code: 1007,
            message: 'Вхід не виконано. Увійдіть у базу',
            data: {'kind': 'NOT_LOGGED_IN'},
          );
        });
      final app = await pumpApp(
        tester,
        rpc,
        location: '/catalogs',
        store: {
          'session.period': '2026-03',
          AuthStoreKeys.lastBase(testServer): baseId,
          AuthStoreKeys.token(testServer, baseId): '$baseId.secret-$olegId',
        },
      );
      return (app, rpc);
    }

    ScreenCallError? lastError(TestApp app) =>
        app.container.read(screenContextProvider).read().lastError;

    testWidgets('a refusal, «Вийти», another person signs in: no last error; '
        'the answer to a call of the previous session that comes after it is '
        'not remembered', (tester) async {
      final late = Completer<void>();
      final (app, rpc) = await pumpOleg(tester, late);
      await expectLater(rpc.call('doc.post', {'id': 'x'}), throwsA(anything));
      // This call is still in flight when the user leaves.
      final slow = rpc
          .call('test.slow')
          .then<Object?>(
            (v) => v,
            onError: (_) {
              return null;
            },
          );
      expect(lastError(app)!.message, refusal.message);

      await app.screen.userChip.logOut();
      expect(lastError(app), isNull);
      await app.login.user(annaId).tap();
      await app.login.password.enterText('secret9');
      await app.login.repeat.enterText('secret9');
      await app.login.keys.enter();
      expect(app.location, '/');
      final heard = _listen(app);
      expect(lastError(app), isNull);

      late.complete();
      await slow;
      await app.screen.settle();
      expect(lastError(app), isNull);
      expect(heard.screens.where((s) => s.contains('error:')), isEmpty);
      // Nor does a bug report of Анна carry it, or the refusal of Олег.
      expect(
        ClientDiagnostics.instance.rpcCalls.toList().map((c) => c.method),
        isNot(anyOf(contains('test.slow'), contains('doc.post'))),
      );
    });

    testWidgets('the answer to a call that went before «Вийти» and comes on '
        'the login screen is not remembered either', (tester) async {
      final late = Completer<void>();
      final (app, rpc) = await pumpOleg(tester, late);
      final slow = rpc
          .call('test.slow')
          .then<Object?>(
            (v) => v,
            onError: (_) {
              return null;
            },
          );
      await app.screen.userChip.logOut();
      expect(app.location, startsWith('/login'));
      late.complete();
      await slow;
      expect(lastError(app), isNull);
      expect(
        ClientDiagnostics.instance.rpcCalls.toList().map((c) => c.method),
        isNot(contains('test.slow')),
      );
    });

    testWidgets('a reset of the base (another generation): the refusal met '
        'before it is no last error; a module listening hears it go', (
      tester,
    ) async {
      final rpc = standardRpc()
        ..diagnostics = ClientDiagnostics.instance
        ..onError('doc.post', refusal);
      final app = await pumpApp(tester, rpc, location: '/catalogs');
      final heard = _listen(app);
      await expectLater(rpc.call('doc.post', {'id': 'x'}), throwsA(anything));
      await app.screen.settle();
      expect(heard.screens.last, contains('error:doc.post'));
      app.feed.newGeneration();
      await app.screen.settle();
      expect(lastError(app), isNull);
      expect(heard.screens.last, isNot(contains('error:')));
    });
  });

  test('the state of a document: posted, marked, its version', () {
    ScreenObject of(JsonMap body) => ScreenObject.ofPage(
      PageContext(
        kind: 'document',
        data: {'type': 'trade.sales_invoice', ...body},
      ),
    )!;
    final posted = of({'status': 'POSTED', 'version': 5});
    expect(posted.posted, isTrue);
    expect(posted.deletionMark, isFalse);
    expect(posted.version, 5);
    final draft = of({'status': 'DRAFT', 'deletionMark': true, 'version': 0});
    expect(draft.posted, isFalse);
    expect(draft.deletionMark, isTrue);
    expect(draft.version, 0);
    expect(of(const {}).version, isNull);
  });
}
