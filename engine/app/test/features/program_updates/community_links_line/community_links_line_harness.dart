// Harness of the line «Стежити за новими версіями» (`CommunityLinksLine`):
// the links of GitHub and of the Telegram channel.
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/program_updates/community_links_line/community_links_line.dart';

import '../../../harness_core/harness.dart';

class CommunityLinksLineHarness extends Harness {
  CommunityLinksLineHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<CommunityLinksLineHarness>(
    'де стежити за новими версіями',
    _isLine,
    CommunityLinksLineHarness.new,
  );

  static bool _isLine(Widget w) => w is CommunityLinksLine;

  ButtonHarness get github => button(const Key('community-github'));

  ButtonHarness get telegram => button(const Key('community-telegram'));

  /// Opens the repository on GitHub.
  Future<void> openGithub() => github.tap();

  /// Opens the Telegram channel.
  Future<void> openTelegram() => telegram.tap();
}
