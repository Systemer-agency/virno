// Checks «Стежити за новими версіями»: the public repository (Watch → Releases)
// and the Telegram channel are plain links whose addresses are defined in one
// place.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/community_links.dart';
import 'package:oblik/features/program_updates/community_links_line/community_links_line.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fixtures.dart';
import '../../../support/program_updates_fixtures.dart';
import '../../../support/test_app.dart';

void main() {
  testWidgets('the line opens GitHub and the channel and says what each '
      'gives', (tester) async {
    final rpc = standardRpc()..downloadBuild();
    final opener = FakeUrlOpener();
    final app = await pumpApp(tester, rpc, overrides: [opener.override]);
    final CommunityLinksLineHarness links = app.screen.consent.links;
    expect(links, showsTextContaining(CommunityLinksLine.lead));
    expect(links, showsTextContaining('Watch → Releases'));
    expect(links, showsTextContaining('новини й обговорення'));
    await links.openGithub();
    await links.openTelegram();
    expect(opener.opened, [communityGithubUrl, communityTelegramUrl]);
  });

  test('the addresses are of the open project', () {
    expect(communityGithubUrl, 'https://github.com/chekchekua/chekchek-ce');
    expect(communityTelegramUrl, 'https://t.me/chekchekua');
  });
}
