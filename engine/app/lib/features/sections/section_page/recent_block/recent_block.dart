import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../../core/ui/actions/app_commands.dart';
import '../../../../core/ui/ds/ds.dart';
import '../../../../core/ui/page_frame/compact_window.dart';
import '../../../auth/auth_controller.dart';
import '../../../bases/bases_api.dart';
import '../../recent_documents.dart';
import 'recent_visits.dart';

export 'recent_visits.dart';

/// What «Нещодавні» shows: the documents the user opened, or the section's
/// latest documents by date.
enum RecentMode {
  /// «Мої»: opened by the user, newest first ([recentVisitsProvider]).
  mine,

  /// «Усі» («Останні в розділі»): the section's latest documents by date.
  all,
}

/// The user's «Мої · Усі» choice in this session, keyed by a section's document
/// types; a section without a choice shows «Мої» while there are any. A login,
/// another user or another database starts without it.
final recentModeProvider =
    NotifierProvider<RecentModeChoice, Map<String, RecentMode>>(
      RecentModeChoice.new,
    );

class RecentModeChoice extends Notifier<Map<String, RecentMode>> {
  @override
  Map<String, RecentMode> build() {
    // «Усі» chosen before «Вийти» stayed for the next login
    ref
      ..watch(clientBaseIdProvider)
      ..watch(authProvider.select((a) => a.user?.id));
    return const {};
  }

  void choose(String section, RecentMode mode) =>
      state = {...state, section: mode};
}

/// The «Нещодавні» block of a section's workplace:
///
/// * «Мої»: the section documents the user opened ([recentVisitsProvider], read
///   with the current rights through `doc.list {ids}`: a deleted document, or
///   one the user can no longer read, drops out quietly);
/// * «Усі»: «Останні в розділі», the section's latest documents by date; the
///   block shows them, with the hint «Тут з'являться документи, які ви
///   відкриватимете», until the user has opened any.
///
/// «Усі документи розділу», under the rows, opens the journal of every type in
/// the section.
/// Enter, F2 or a double click opens a document.
///
/// **Desktop and tablet**: a table in the height the page gives, with as many
/// rows as the height holds. The table never scrolls inside the page, so a
/// finger or the wheel on it scrolls the page (on a tablet held upright the
/// page scrolls under «Нещодавні»; in a low window the column scrolls and
/// «Нещодавні» keep five rows). The rest is in the journal («Усі документи
/// розділу»).
///
/// **Phone** ([CompactWindow]): exactly [DsWorkspace.recentPhoneCards] cards at
/// their natural height, without separate scrolling or the «Таблиця / Картки»
/// switch; a finger on them scrolls the page. Then comes «Усі документи
/// розділу».
class RecentBlock extends ConsumerWidget {
  const RecentBlock({
    super.key,
    required this.org,
    required this.types,
    required this.hasActions,
    required this.onAll,
    this.focusNode,
    this.fill = true,
  });

  /// Whether the table takes the height the page gives (as many rows as it
  /// holds); if `false`, it is as tall as its rows, at most
  /// [DsWorkspace.recentBelowRows] (a tablet, a narrow window; one row when
  /// empty).
  final bool fill;

  final String org;

  /// The section's document types that the user may view.
  final List<String> types;

  /// The section has cards «Створити»: the empty table points to them.
  final bool hasActions;

  /// «Усі документи розділу».
  final VoidCallback onAll;
  final FocusNode? focusNode;

  /// The rows read for a desktop table (the server's limit of
  /// `recentDocuments`); as many as the height holds are shown.
  static const _tableRows = RecentVisits.maxEntries;

  /// The hint under the title while the user has not opened any document of the
  /// section.
  static const hintText = "Тут з'являться документи, які ви відкриватимете";

  String get _section => types.join(',');

  /// The empty table says where a document is created on this screen: the
  /// floating button «＋ Створити» of a phone (there is no block
  /// «Створити» there), the cards «Створити», or the «+» of
  /// the index.
  String _empty(BuildContext context, {required bool phone}) {
    const none = 'Документів розділу ще немає.';
    if (phone) {
      return '$none Створіть перший кнопкою «＋ Створити» внизу екрана.';
    }
    return hasActions
        ? AppCommands.byInput(
            context,
            keys:
                '$none Створіть перший — клавіша 1 або картка в блоці '
                '«Створити».',
            touch: '$none Створіть перший карткою в блоці «Створити».',
          )
        : AppCommands.byInput(
            context,
            keys:
                '$none Створіть перший клавішею ${AppCommands.createKey} або кнопкою «+» біля '
                'виду документа в переліку «Усе в розділі».',
            touch:
                '$none Створіть перший кнопкою «+» біля виду документа в '
                'переліку «Усе в розділі».',
          );
  }

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final phone = CompactWindow.of(context);
    final limit = phone ? DsWorkspace.recentPhoneCards : _tableRows;
    // The ids alone: the block reads again only when they change.
    final joined = ref.watch(
      recentVisitsProvider.select(
        (v) => recentIdsOf(v, types, limit: recentIdsMax).join(','),
      ),
    );
    final ids = joined.isEmpty ? const <String>[] : joined.split(',');
    final chosen = ref.watch(recentModeProvider.select((m) => m[_section]));
    // Shows «Мої» while there are any. The opened documents may all be gone
    // (deleted, or no longer permitted); then «Усі» is shown, as when the user
    // has opened none.
    final own = ids.isEmpty
        ? const <Object>[]
        : ref
              .watch(
                recentDocumentsProvider((
                  org: org,
                  types: _section,
                  limit: limit,
                  ids: joined,
                )),
              )
              .value;
    final none = ids.isEmpty || (own != null && own.isEmpty);
    final mode = chosen ?? (none ? RecentMode.all : RecentMode.mine);
    final mine = mode == RecentMode.mine;

    final title = const SectionTitle('Нещодавні', key: Key('ws-recent-title'));
    final toggle = AppSegmented<RecentMode>(
      key: const Key('ws-recent-mode'),
      segments: const [
        AppSegment(
          RecentMode.mine,
          'Мої',
          key: Key('ws-recent-mine'),
          tooltip: 'Документи розділу, які ви відкривали',
        ),
        AppSegment(
          RecentMode.all,
          'Усі',
          key: Key('ws-recent-latest'),
          tooltip: 'Останні документи розділу за датою',
        ),
      ],
      selected: mode,
      onChanged: (m) =>
          ref.read(recentModeProvider.notifier).choose(_section, m),
    );
    final notes = [
      if (!mine)
        Text(
          'Останні в розділі',
          key: const Key('ws-recent-caption'),
          style: DsText.captionMuted(context),
        ),
      if (none)
        Text(
          hintText,
          key: const Key('ws-recent-hint'),
          style: DsText.captionMuted(context),
        ),
    ];
    final all = keyedAction(
      TextButton.icon(
        key: const Key('ws-recent-all'),
        onPressed: onAll,
        icon: const Icon(DsIcons.arrowRight),
        iconAlignment: IconAlignment.end,
        label: const Text('Усі документи розділу'),
      ),
    );
    final table = RecentDocumentsTable(
      key: ValueKey('recent:$org:$_section:${mine ? 'mine' : 'all'}'),
      org: org,
      types: types,
      ids: mine ? ids : null,
      limit: limit,
      cards: phone,
      fitHeight: fill,
      rows: fill ? null : DsWorkspace.recentBelowRows,
      focusNode: focusNode,
      semanticsId: 'grid:section.recent',
      emptyText: mine
          ? 'Ви ще не відкривали документів розділу. $hintText.'
          : _empty(context, phone: phone),
    );
    final card = DsCard(
      margin: EdgeInsets.zero,
      clipBehavior: Clip.antiAlias,
      child: table,
    );

    if (phone) {
      // A finger reads it from the top and goes on scrolling the page.
      return Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        mainAxisSize: MainAxisSize.min,
        children: [
          Row(
            children: [
              Expanded(child: title),
              toggle,
            ],
          ),
          for (final n in notes) ...[const SizedBox(height: DsSpace.xxs), n],
          const SizedBox(height: DsSpace.xs),
          card,
          Align(alignment: AlignmentDirectional.centerStart, child: all),
        ],
      );
    }
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      mainAxisSize: MainAxisSize.min,
      children: [
        Row(
          children: [
            Expanded(
              child: Wrap(
                spacing: DsSpace.md,
                crossAxisAlignment: WrapCrossAlignment.center,
                children: [
                  title,
                  for (final (i, n) in notes.indexed) ...[
                    if (i > 0)
                      ExcludeSemantics(
                        child: Text('·', style: DsText.captionMuted(context)),
                      ),
                    n,
                  ],
                ],
              ),
            ),
            toggle,
          ],
        ),
        const SizedBox(height: DsSpace.xs),
        // As tall as its rows, up to the height the page gives, so a few
        // documents leave no empty card below them; the way to the rest is
        // right under them.
        if (fill) Flexible(child: card) else card,
        Align(alignment: AlignmentDirectional.centerStart, child: all),
      ],
    );
  }
}
