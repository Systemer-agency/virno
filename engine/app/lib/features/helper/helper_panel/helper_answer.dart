import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter_markdown_plus/flutter_markdown_plus.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/screen_edits.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../shell/screen_context.dart';
import '../../../shell/target_opener.dart';
import '../../help/help_markdown.dart' show markdownToCopyText;
import '../../help/help_page/help_page.dart' show helpStyleSheet;
import '../helper_chat.dart';
import '../helper_drafts.dart';
import '../helper_links.dart';
import 'helper_leave.dart';

/// An answer: its text with the links to the screens, what was read for it and
/// «Копіювати».
class HelperAnswer extends ConsumerWidget {
  const HelperAnswer(this.answer, {super.key});

  final ChatAnswer answer;

  Future<void> _open(BuildContext context, WidgetRef ref, String? href) async {
    final target = helperTarget(href);
    if (target == null) return;
    final outcome = await openTarget(ref, target);
    if (!context.mounted) return;
    if (outcome case TargetRefused(:final reason)) {
      showSnack(context, reason, tone: StatusTone.warning);
    } else {
      leaveHelper(context);
    }
  }

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final text = helperMarkdown(answer.text);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        if (answer.sources.isNotEmpty)
          Padding(
            padding: const EdgeInsets.only(bottom: DsSpace.xs),
            child: Text(
              'Прочитано: ${answer.sources.join(', ')}',
              style: DsText.captionMuted(context),
            ),
          ),
        if (text.isNotEmpty)
          SelectionArea(
            child: MarkdownBody(
              data: text,
              styleSheet: _styleOf(context),
              onTapLink: (_, href, _) => unawaited(_open(context, ref, href)),
              // An answer has no pictures; one that slipped through is its words.
              imageBuilder: (_, _, alt) => Text(alt ?? ''),
            ),
          ),
        if (answer.cut)
          Text(
            'Відповідь обірвалася: вона вийшла задовгою. Попросіть продовжити.',
            style: DsText.captionMuted(context),
          ),
        for (final (i, draft) in answer.drafts.indexed)
          Padding(
            padding: const EdgeInsets.only(top: DsSpace.md),
            child: HelperDraftCard(draft, number: i + 1),
          ),
        if (text.isNotEmpty)
          ToolbarIconButton(
            icon: DsIcons.copy,
            tooltip: 'Копіювати відповідь',
            dense: true,
            onPressed: () async {
              await Clipboard.setData(
                ClipboardData(text: markdownToCopyText(text)),
              );
              if (context.mounted) showSnack(context, 'Відповідь скопійовано');
            },
          ),
      ],
    );
  }

  /// The style of the help at the size of the panel.
  static MarkdownStyleSheet _styleOf(BuildContext context) {
    final help = helpStyleSheet(Theme.of(context));
    final body = help.p?.copyWith(fontSize: DsFontSize.body);
    return help.copyWith(
      p: body,
      a: help.a?.copyWith(fontSize: DsFontSize.body),
      listBullet: body,
      blockquote: body,
      tableHead: help.tableHead?.copyWith(fontSize: DsFontSize.body),
      tableBody: body,
      h1: DsText.title(context),
      h2: DsText.title(context),
      h3: DsText.strong(context),
    );
  }
}

/// A document the helper has filled in: what is in it, and the button that
/// opens it as a form or puts it into the form on the screen. Nothing is saved
/// by either.
class HelperDraftCard extends ConsumerWidget {
  const HelperDraftCard(this.draft, {super.key, required this.number});

  final HelperDraft draft;

  /// Its place in the answer, from 1.
  final int number;

  /// The rows of a table part shown before «Ще N».
  static const _rows = 6;

  void _open(BuildContext context, WidgetRef ref) {
    ref
        .read(targetOpenerProvider)
        .openDocument(type: draft.type, body: draft.body);
    leaveHelper(context);
  }

  Future<void> _fill(BuildContext context, WidgetRef ref) async {
    final screen = ref.read(screenContextProvider);
    final used = ref.read(helperUsedDraftsProvider.notifier);
    final result = await screen.applyEdits(
      ScreenEdits(
        target: draft.target!,
        stamp: draft.stamp ?? screen.read().object?.stamp ?? '',
        edits: draft.edits,
        by: 'Помічник',
      ),
    );
    if (result.isApplied) used.add(draft);
    if (!context.mounted) return;
    showSnack(
      context,
      result.isApplied
          ? 'Вписано у форму. Перевірте документ і запишіть його'
          : result.message,
      tone: result.isApplied ? StatusTone.info : StatusTone.warning,
    );
  }

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final scheme = Theme.of(context).colorScheme;
    final used = ref.watch(helperUsedDraftsProvider).contains(draft);
    final key = Key('helper-draft-$number');
    return DecoratedBox(
      decoration: BoxDecoration(
        color: scheme.surface,
        border: Border.all(color: scheme.outlineVariant),
        borderRadius: BorderRadius.circular(DsShape.of(context).radiusCard),
      ),
      child: Padding(
        padding: const EdgeInsets.all(DsSpace.lg),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            SectionTitle.minor(draft.label, icon: DsIcons.docAdd, maxLines: 2),
            Text(
              draft.isNew
                  ? 'Чернетка: ще ніде не записана'
                  : used
                  ? 'У формі на екрані: ще не записано'
                  : 'Для форми на екрані: ще не вписано',
              style: DsText.captionMuted(context),
            ),
            if (draft.header.isNotEmpty) ...[
              const SizedBox(height: DsSpace.md),
              KeyValueList(
                items: [
                  for (final l in draft.header) KeyValue(l.label, l.value),
                ],
              ),
            ],
            for (final table in draft.tables) ...[
              const SizedBox(height: DsSpace.md),
              Text(table.label, style: DsText.strong(context)),
              for (final row in table.rows.take(_rows)) ...[
                const SizedBox(height: DsSpace.xs),
                if (row.label.isNotEmpty) Text(row.label),
                if (row.value.isNotEmpty)
                  Text(row.value, style: DsText.muted(context)),
              ],
              if (table.rows.length > _rows)
                Text(
                  'Ще рядків: ${table.rows.length - _rows}',
                  style: DsText.muted(context),
                ),
            ],
            if (draft.totals.isNotEmpty) ...[
              const SizedBox(height: DsSpace.md),
              KeyValueList(
                numeric: true,
                items: [
                  for (final (i, l) in draft.totals.indexed)
                    KeyValue(
                      l.label,
                      l.value,
                      emphasis: i == draft.totals.length - 1,
                    ),
                ],
              ),
            ],
            for (final warning in draft.warnings)
              Padding(
                padding: const EdgeInsets.only(top: DsSpace.md),
                child: NoticeBanner(tone: StatusTone.warning, text: warning),
              ),
            const SizedBox(height: DsSpace.lg),
            Align(
              alignment: AlignmentDirectional.centerStart,
              child: keyedAction(
                draft.isNew
                    ? FilledButton(
                        key: key,
                        onPressed: () => _open(context, ref),
                        child: const Text('Відкрити форму'),
                      )
                    : FilledButton(
                        key: key,
                        onPressed: used
                            ? null
                            : () => unawaited(_fill(context, ref)),
                        child: Text(
                          used ? 'Вписано у форму' : 'Вписати у форму',
                        ),
                      ),
              ),
            ),
          ],
        ),
      ),
    );
  }
}
