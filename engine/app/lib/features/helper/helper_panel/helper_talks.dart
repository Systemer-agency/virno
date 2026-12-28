import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/format/formatters.dart';
import '../../../core/format/plural.dart';
import '../../../core/ui/ds/ds.dart';
import '../helper_chat.dart';
import '../helper_history.dart';

/// The earlier conversations, the newest first. A press goes on with one.
class HelperTalks extends ConsumerWidget {
  const HelperTalks({super.key, required this.onOpen});

  final ValueChanged<HelperTalk> onOpen;

  void _removed(BuildContext context, WidgetRef ref, List<HelperTalk> talks) {
    final history = ref.read(helperHistoryProvider.notifier);
    showSnack(
      context,
      talks.length == 1 ? 'Розмову видалено' : 'Усі розмови видалено',
      action: SnackAction('Повернути', () => history.restore(talks)),
    );
  }

  void _remove(BuildContext context, WidgetRef ref, HelperTalk talk) {
    final chat = ref.read(helperChatProvider.notifier);
    // What is deleted is not gone on with, or the next answer would keep it
    // again.
    if (chat.talk == talk.id) chat.clear();
    ref.read(helperHistoryProvider.notifier).remove(talk.id);
    _removed(context, ref, [talk]);
  }

  void _removeAll(BuildContext context, WidgetRef ref, List<HelperTalk> talks) {
    ref.read(helperChatProvider.notifier).clear();
    ref.read(helperHistoryProvider.notifier).removeAll();
    _removed(context, ref, talks);
  }

  /// «сьогодні, 14:05».
  static String when(DateTime at, DateTime now) {
    final time =
        '${at.hour.toString().padLeft(2, '0')}:'
        '${at.minute.toString().padLeft(2, '0')}';
    final days = DateTime(
      now.year,
      now.month,
      now.day,
    ).difference(DateTime(at.year, at.month, at.day)).inHours;
    // A day of the clock change has 23 or 25 hours.
    return switch ((days / 24).round()) {
      0 => 'сьогодні, $time',
      1 => 'учора, $time',
      _ => '${Fmt.date(Fmt.iso(at))}, $time',
    };
  }

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final talks = ref.watch(helperHistoryProvider);
    ref.watch(helperChatProvider);
    final open = ref.read(helperChatProvider.notifier).talk;
    final now = DateTime.now();
    const note =
        'Розмови лежать лише в цьому браузері: останні '
        '${HelperHistory.mostTalks}. Файли в них не зберігаються.';
    if (talks.isEmpty) {
      return Padding(
        padding: const EdgeInsets.all(DsSpace.xxl),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text('Розмов ще немає', style: DsText.strong(context)),
            const SizedBox(height: DsSpace.xs),
            Text(note, style: DsText.muted(context)),
          ],
        ),
      );
    }
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Expanded(
          child: ListView.builder(
            padding: const EdgeInsets.symmetric(vertical: DsSpace.md),
            itemCount: talks.length,
            itemBuilder: (context, i) {
              final talk = talks[i];
              final said = talk.lines.length;
              return keyedAction(
                ListTile(
                  key: Key('helper-talk-$i'),
                  selected: talk.id == open,
                  contentPadding: const EdgeInsets.only(
                    left: DsSpace.xl,
                    right: DsSpace.xs,
                  ),
                  title: Text(
                    talk.title,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                  ),
                  subtitle: Text(
                    [
                      when(talk.at, now),
                      '$said ${pluralForm(said, 'повідомлення', 'повідомлення', 'повідомлень')}',
                      if (talk.id == open) 'відкрита',
                    ].join(' · '),
                    style: DsText.captionMuted(context),
                  ),
                  trailing: ToolbarIconButton(
                    key: Key('helper-talk-remove-$i'),
                    icon: DsIcons.delete,
                    tooltip: 'Видалити розмову',
                    onPressed: () => _remove(context, ref, talk),
                  ),
                  onTap: () => onOpen(talk),
                ),
              );
            },
          ),
        ),
        Padding(
          padding: const EdgeInsets.fromLTRB(
            DsSpace.xl,
            DsSpace.md,
            DsSpace.md,
            DsSpace.md,
          ),
          child: Row(
            children: [
              Expanded(child: Text(note, style: DsText.captionMuted(context))),
              DangerButton.text(
                key: const Key('helper-talks-remove'),
                onPressed: () => _removeAll(context, ref, talks),
                label: const Text('Видалити всі'),
              ),
            ],
          ),
        ),
      ],
    );
  }
}
