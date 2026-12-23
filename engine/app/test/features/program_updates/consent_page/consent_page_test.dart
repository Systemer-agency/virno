// Checks the first-start consent of a downloadable build. Before «Перший
// запуск» there is a short notice (a version before 1.0, check the results,
// make backups, the check for new versions) and a checkbox without which
// nothing goes on. Space ticks it, Enter goes on. The consent is accepted once
// (`server.consent.set {version}`) and asked again when the text gets a higher
// number; other builds ask nothing.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/community_links.dart';
import 'package:oblik/features/program_updates/consent_page/consent_page.dart';
import 'package:oblik/features/program_updates/updates_api.dart';

import '../../../features/bases/bases_manager/bases_manager_harness.dart';
import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/fixtures_auth.dart';
import '../../../support/program_updates_fixtures.dart';
import '../../../support/test_app.dart';

/// The first start from an archive: no database yet, and the server of a
/// downloadable build.
FakeRpc _firstStart({int? accepted, String status = 'LATEST'}) {
  final rpc =
      withServerAdmin(
          withAuth(standardRpc(), serverAdmin: serverAdminFirstStart),
        )
        ..onValue('infobase.list', {'bases': <Object?>[]})
        ..onValue('infobase.template.list', <Object?>[]);
  return rpc..downloadBuild(accepted: accepted, status: status);
}

void main() {
  testWidgets('the first start asks the consent before «Перший запуск»: '
      'Space ticks, Enter goes on', (tester) async {
    final rpc = _firstStart();
    final app = await pumpApp(tester, rpc, location: '/');
    final ConsentPageHarness consent = app.screen.consent;
    expect(consent, isShown);
    expect(app.screen.has(FirstRunWizardHarness.kind), isFalse);
    expect(consent, showsTextContaining('chekchek активно розробляється'));
    // The program's own version, presented as a version before 1.0.
    expect(consent, showsTextContaining('Ви користуєтеся версією 0.22.0.'));
    expect(consent, showsTextContaining('До виходу версії 1.0 формат даних'));
    expect(consent, showsTextContaining('Перевіряйте результати'));
    expect(consent, showsTextContaining('резервні копії баз'));
    expect(consent.updatesText, isShown);
    expect(consent, showsTextContaining('номер останнього випуску'));
    expect(consent, showsTextContaining('Дані обліку нікуди не надсилаються'));
    expect(consent.links.github, isShown);
    expect(consent.links.telegram, isShown);

    // The focus starts on the checkbox; Enter does nothing until it is ticked.
    expect(consent.tickHasFocus, isTrue);
    expect(consent.next.isEnabled, isFalse);
    await consent.keys.enter();
    expect(rpc.count('server.consent.set'), 0);
    expect(consent, isShown);

    await consent.keys.space();
    expect(consent.isTicked, isTrue);
    expect(consent.next.isEnabled, isTrue);
    await consent.keys.enter();
    expect(rpc.lastParams('server.consent.set'), {'version': consentVersion});
    expect(app.screen.has(ConsentPageHarness.kind), isFalse);
    // The program moves on to its first screen.
    expect(app.screen.single(FirstRunWizardHarness.kind), isShown);
  });

  testWidgets('accepted once — not asked again; a text of a higher number '
      'asks again', (tester) async {
    final rpc = _firstStart(accepted: consentVersion);
    final app = await pumpApp(tester, rpc, location: '/');
    expect(app.screen.has(ConsentPageHarness.kind), isFalse);
    expect(app.screen.single(FirstRunWizardHarness.kind), isShown);

    final older = _firstStart(accepted: consentVersion - 1);
    final again = await pumpApp(tester, older, location: '/');
    expect(again.screen.consent, isShown);
  });

  testWidgets('a click on the tick and on «Далі» do the same', (tester) async {
    final rpc = _firstStart();
    final app = await pumpApp(tester, rpc, location: '/');
    final consent = app.screen.consent;
    await consent.toggle();
    expect(consent.isTicked, isTrue);
    await consent.toggle();
    expect(consent.isTicked, isFalse);
    await consent.toggle();
    await consent.next.tap();
    expect(rpc.count('server.consent.set'), 1);
    expect(app.screen.has(ConsentPageHarness.kind), isFalse);
  });

  testWidgets('the links open the repository and the channel', (tester) async {
    final rpc = _firstStart();
    final opener = FakeUrlOpener();
    final app = await pumpApp(
      tester,
      rpc,
      location: '/',
      overrides: [opener.override],
    );
    final consent = app.screen.consent;
    await consent.links.openGithub();
    await consent.links.openTelegram();
    expect(opener.opened, [communityGithubUrl, communityTelegramUrl]);
    expect(consent, isShown, reason: 'a link is no consent');
  });

  testWidgets('a build without the check for new versions does not speak of '
      'it', (tester) async {
    final rpc = _firstStart(status: 'UNAVAILABLE');
    final app = await pumpApp(tester, rpc, location: '/');
    expect(app.screen.consent.updatesText, isNotShown);
  });

  testWidgets('any other build and an older server ask nothing', (
    tester,
  ) async {
    final rpc =
        withServerAdmin(
            withAuth(standardRpc(), serverAdmin: serverAdminFirstStart),
          )
          ..onValue('infobase.list', {'bases': <Object?>[]})
          ..onValue('infobase.template.list', <Object?>[])
          ..onValue('server.consent.get', {'required': false});
    final app = await pumpApp(tester, rpc, location: '/');
    expect(app.screen.has(ConsentPageHarness.kind), isFalse);
    expect(app.screen.single(FirstRunWizardHarness.kind), isShown);

    // No such method at all: −32601.
    final old = await pumpApp(tester, standardRpc(), location: '/');
    expect(old.screen.has(ConsentPageHarness.kind), isFalse);
  });

  test('the text of the consent says it plainly', () {
    expect(
      ConsentPage.versionLine('0.23.0'),
      'Ви користуєтеся версією 0.23.0. До виходу версії 1.0 формат даних і '
      'можливості програми можуть змінюватися.',
    );
    // An older server reports no version; the text still says plainly that it
    // is before 1.0.
    expect(ConsentPage.versionLine(''), startsWith('Це версія до 1.0'));
    expect(ConsentPage.tickLabel, contains('версія до 1.0'));
    expect(ConsentPage.updatesText, contains('GitHub'));
    expect(ConsentPage.updatesText, contains('«Про програму»'));
    expect(const ConsentState(required: true).pending, isTrue);
    expect(
      const ConsentState(
        required: true,
        acceptedVersion: consentVersion,
      ).pending,
      isFalse,
    );
    expect(ConsentState.none.pending, isFalse);
  });
}
