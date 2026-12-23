import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/community_links.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/error_view/error_view.dart';
import '../../../core/ui/url_opener.dart';

/// One line on where to follow new versions: the open repository on GitHub
/// («Watch → Releases» notifies of every release) and the Telegram channel
/// (news and discussion). These are plain links ([communityGithubUrl],
/// [communityTelegramUrl]), with no pop-up window and no reminder. Shown in the
/// first-start consent and in «Про програму».
class CommunityLinksLine extends ConsumerWidget {
  const CommunityLinksLine({super.key});

  /// The words before the links.
  static const lead = 'Стежити за новими версіями:';

  /// The GitHub hint: how to get notified of a release there.
  static const githubHint = '«Watch → Releases» — сповіщення про нові версії';

  static const telegramHint = 'новини й обговорення';

  Future<void> _open(BuildContext context, WidgetRef ref, String url) async {
    final ok = await ref.read(urlOpenerProvider)(url);
    if (!ok && context.mounted) {
      showErrorSnack(
        context,
        UserError('Не вдалося відкрити посилання $url. Скопіюйте його вручну.'),
      );
    }
  }

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final muted = DsText.captionMuted(context);
    Widget link(Key key, String label, String url, String hint) => Wrap(
      crossAxisAlignment: WrapCrossAlignment.center,
      spacing: DsSpace.xs,
      children: [
        TextButton.icon(
          key: key,
          onPressed: () => unawaited(_open(context, ref, url)),
          icon: const Icon(Icons.open_in_new),
          label: Text(label),
        ),
        Text(hint, style: muted),
      ],
    );
    // The lead, then one link per line with what it offers: in a card as wide
    // as the login form, the hints do not fit side by side.
    return Column(
      key: const Key('community-links'),
      crossAxisAlignment: CrossAxisAlignment.start,
      mainAxisSize: MainAxisSize.min,
      children: [
        Text(lead, style: muted),
        link(
          const Key('community-github'),
          'GitHub',
          communityGithubUrl,
          githubHint,
        ),
        link(
          const Key('community-telegram'),
          'Telegram-канал',
          communityTelegramUrl,
          telegramHint,
        ),
      ],
    );
  }
}
