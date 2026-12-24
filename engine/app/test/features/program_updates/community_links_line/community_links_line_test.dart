// Checks «Стежити за новими версіями»: the public repository (Watch → Releases)
// is a plain link whose address is defined in one place.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/community_links.dart';
import 'package:oblik/features/program_updates/community_links_line/community_links_line.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fixtures.dart';
import '../../../support/program_updates_fixtures.dart';
import '../../../support/test_app.dart';

void main() {
  testWidgets('the line opens GitHub and says what it gives', (tester) async {
    final rpc = standardRpc()..downloadBuild();
    final opener = FakeUrlOpener();
    final app = await pumpApp(tester, rpc, overrides: [opener.override]);
    final CommunityLinksLineHarness links = app.screen.consent.links;
    expect(links, showsTextContaining(CommunityLinksLine.lead));
    expect(links, showsTextContaining('Watch → Releases'));
    await links.openGithub();
    expect(opener.opened, [communityGithubUrl]);
  });

  test('the address is of the open project', () {
    expect(communityGithubUrl, 'https://github.com/Systemer-agency/virno');
  });
}
