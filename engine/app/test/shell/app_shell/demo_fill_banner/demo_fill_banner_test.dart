// A demo database with volume fills its last days in the background while the
// accountant works in it. A strip over every screen shows how far the filling
// has got and offers «Зупинити»; once the filling ends, the strip shows how it
// ended until «Закрити».
import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/features/auth/auth_controller.dart';
import 'package:oblik/features/bases/bases_api.dart';
import 'package:oblik/features/bases/demo_fill.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fixtures.dart';
import '../../../support/fixtures_auth.dart';
import '../../../support/test_app.dart';

JsonMap _seeding({
  required String cursor,
  required int done,
  bool complete = false,
}) => {
  'volume': 'FULL',
  'from': '2025-01',
  'through': '2025-03-31',
  'cursor': cursor,
  'complete': complete,
  'months': 3,
  'monthsDone': done,
};

/// Starts filling the database of [app] from the setup.
void _start(TestApp app) => unawaited(
  app.container
      .read(demoFillProvider.notifier)
      .run(
        app.container.read(basesApiProvider),
        id: 'nova-baza-5e6f',
        name: 'Повна демо',
        first: BaseSeeding.fromJson(_seeding(cursor: '2024-12-31', done: 0)),
      ),
);

void main() {
  testWidgets('the strip shows the filling while the work goes on, and its '
      'outcome until «Закрити»', (tester) async {
    final steps = <Completer<Object?>>[Completer(), Completer()];
    final rpc = standardRpc()
      ..on('infobase.demo.extend', (_) => steps.first.future);
    final app = await pumpApp(tester, rpc, location: '/documents');
    final DemoFillBannerHarness strip = app.screen.demoFill;
    expect(strip.notice, isNotShown);

    _start(app);
    await app.screen.pump();
    expect(strip.notice, isShown);
    expect(strip.notice.isStrip, isTrue);
    expect(
      strip.notice,
      showsTextContaining(
        'База «Повна демо»: заповнення демо-даних: довідники й залишки',
      ),
    );
    expect(strip.notice, showsTextContaining('Працювати в базі можна'));
    expect(strip.closeButton, isNotShown);
    // The database screen stays where it was.
    expect(app.location, '/documents');

    steps.removeAt(0).complete({
      'seeding': _seeding(cursor: '2025-02-14', done: 1),
    });
    await app.screen.pump();
    await app.screen.pump();
    expect(strip.notice, showsTextContaining('лютий 2025, день 14 з 28'));

    steps.first.complete({
      'seeding': _seeding(cursor: '2025-03-31', done: 3, complete: true),
    });
    await app.screen.settle();
    expect(rpc.count('infobase.demo.extend'), 2);
    expect(strip.notice.tone, StatusTone.success);
    expect(
      strip.notice,
      showsTextContaining('демо-дані заповнено до 31.03.2025'),
    );
    expect(strip.stopButton, isNotShown);
    await strip.closeButton.tap();
    expect(strip.notice, isNotShown);
  });

  testWidgets('«Зупинити» cancels the operation of the server, ends the '
      'filling with the answer that runs and says how to continue', (
    tester,
  ) async {
    final step = Completer<Object?>();
    final rpc = standardRpc()
      ..on(
        'infobase.demo.extend',
        (p) => p['stop'] == true
            ? Future.value({'seeding': _seeding(cursor: '2025-01-20', done: 0)})
            : step.future,
      );
    final app = await pumpApp(tester, rpc, location: '/documents');
    final DemoFillBannerHarness strip = app.screen.demoFill;
    _start(app);
    await app.screen.pump();
    // The strip appears (DsAppear) while the step is still running.
    await app.screen.pump(DsDuration.bannerIn);
    await strip.stopButton.tapWithoutSettle();
    await app.screen.pump();
    expect(strip.notice, showsTextContaining('зупиняю після поточного кроку'));
    step.complete({'seeding': _seeding(cursor: '2025-01-31', done: 1)});
    await app.screen.settle();
    // One call of the filling and one that cancels it on the server.
    expect(rpc.count('infobase.demo.extend'), 2);
    expect(rpc.lastParams('infobase.demo.extend'), {
      'id': 'nova-baza-5e6f',
      'stop': true,
    });
    expect(strip.notice.tone, StatusTone.warning);
    expect(strip.notice, showsTextContaining('зупинено'));
    expect(strip.notice, showsTextContaining('«Дозаповнити демо-дані»'));
  });

  // The filling belongs to the session that started it. After «Вийти» the next
  // user gets neither its strip nor the rejection of a step made without the
  // session, and the filling makes no requests with the next user's session.
  testWidgets('«Вийти» while the filling runs: it stops at its step, the '
      'next person sees no strip of it', (tester) async {
    final first = Completer<Object?>();
    var calls = 0;
    final rpc = withAuth(standardRpc(), signedIn: olegId)
      ..on('infobase.demo.extend', (_) {
        calls++;
        return calls == 1
            ? first.future
            : {
                'seeding': _seeding(
                  cursor: '2025-03-31',
                  done: 3,
                  complete: true,
                ),
              };
      });
    final app = await pumpApp(
      tester,
      rpc,
      location: '/documents',
      store: {
        'session.period': '2026-03',
        AuthStoreKeys.lastBase(testServer): baseId,
        AuthStoreKeys.token(testServer, baseId): '$baseId.secret-$olegId',
      },
      pinnedMenu: true,
    );
    _start(app);
    await app.screen.pump();
    expect(app.screen.demoFill.notice, isShown);

    await app.screen.userChip.logOut();
    await app.login.user(annaId).tap();
    await app.login.password.enterText('secret9');
    await app.login.repeat.enterText('secret9');
    await app.login.keys.enter();
    expect(app.location, '/');

    first.complete({'seeding': _seeding(cursor: '2025-02-14', done: 1)});
    await app.screen.settle();
    expect(calls, 1);
    expect(app.container.read(demoFillProvider), isNull);
    expect(app.screen.demoFill.notice, isNotShown);
  });
}
