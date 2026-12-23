// Checks the new-version notice at startup: a strip over every screen when the
// server's check finds a newer release. «Що нового і завантажити» opens the
// release page; «Пізніше» hides the strip until the next start (the mark in the
// header stays). There is no dialog window. Only the user at the computer that
// runs the program sees the notice; other builds show nothing.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/features/program_updates/updates_api.dart';
import 'package:oblik/features/program_updates/update_notice/update_notice.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fixtures.dart';
import '../../../support/program_updates_fixtures.dart';
import '../../../support/test_app.dart';

void main() {
  testWidgets('a newer release: the strip with the version, its page, and '
      '«Пізніше» until the next start', (tester) async {
    final rpc = standardRpc()
      ..downloadBuild(accepted: consentVersion, status: 'NEWER');
    final opener = FakeUrlOpener();
    final app = await pumpApp(tester, rpc, overrides: [opener.override]);
    final UpdateNoticeHarness notice = app.screen.updateNotice;
    expect(notice.notice, isShown);
    expect(
      notice.notice,
      showsTextContaining('Вийшла нова версія chekchek 0.23.0'),
    );
    expect(notice.notice, showsTextContaining('чи потрібна нова база'));
    // The program works under it: the header is there.
    expect(app.screen.updateMark.button, isShown);

    await notice.open();
    expect(opener.opened, [releasePage]);
    expect(notice.notice, isShown, reason: 'reading the page is no «Пізніше»');

    await notice.later();
    expect(rpc.lastParams('server.updateCheck.set'), {'postpone': '0.23.0'});
    expect(notice.notice, isNotShown);
    expect(
      app.screen.updateMark.button,
      isShown,
      reason: 'the mark of the header stays',
    );
  });

  testWidgets('the first check of the start is waited for', (tester) async {
    final rpc = standardRpc()
      ..downloadBuild(accepted: consentVersion, status: 'NEWER');
    var waiting = true;
    final answer = rpc.handlerOf('server.updateCheck.get')!;
    rpc.on(
      'server.updateCheck.get',
      (p) => waiting ? updateCheckJson('WAITING') : answer(p),
    );
    final app = await pumpApp(tester, rpc);
    expect(app.screen.updateNotice.notice, isNotShown);
    waiting = false;
    await tester.pump(updateCheckPoll);
    await tester.pumpAndSettle();
    expect(app.screen.updateNotice.notice, isShown);
  });

  testWidgets('nothing to tell: the latest, a failed check, another build, '
      'a colleague over the network', (tester) async {
    for (final status in ['LATEST', 'FAILED', 'OFF', 'UNAVAILABLE']) {
      final rpc = standardRpc()
        ..downloadBuild(accepted: consentVersion, status: status);
      final app = await pumpApp(tester, rpc);
      expect(app.screen.updateNotice.notice, isNotShown, reason: status);
      expect(app.screen.updateMark.button, isNotShown, reason: status);
    }
    final far = standardRpc()
      ..onValue('server.consent.get', {'required': false})
      ..onValue(
        'server.updateCheck.get',
        updateCheckJson('NEWER', mayChange: false),
      );
    final app = await pumpApp(tester, far);
    expect(app.screen.updateNotice.notice, isNotShown);
    expect(app.screen.updateMark.button, isShown);
    // An older server: no such method.
    final old = await pumpApp(tester, standardRpc());
    expect(old.screen.updateNotice.notice, isNotShown);
  });

  test('the text names the version, sends to «Що нового» and asks for a copy '
      'of the data; it does not promise that the bases open', () {
    final text = UpdateNotice.textOf('1.2.3');
    expect(text, contains('1.2.3'));
    expect(text, contains('прочитайте «Що нового»'));
    expect(text, contains('чи потрібна нова база'));
    expect(text, contains('зробіть копію теки даних'));
    expect(text, isNot(contains('збережуться')));
  });
}
