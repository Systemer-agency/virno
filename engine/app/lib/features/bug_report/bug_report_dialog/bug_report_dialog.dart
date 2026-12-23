import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/diagnostics/client_diagnostics.dart';
import '../../../core/json.dart';
import '../../../core/models/meta.dart';
import '../../../core/models/server_enums.g.dart';
import '../../../core/providers.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/error_view/error_view.dart';
import '../../../core/ui/file_saver.dart';
import '../../../core/ui/form_dialog/form_dialog.dart';
import '../../../core/ui/url_opener.dart';
import '../bug_report_context.dart';
import '../bug_token_api.dart';
import '../report_zip.dart';

/// The answer of `bug.report`.
class BugReportResult {
  const BugReportResult({
    required this.id,
    required this.queued,
    this.number,
    this.url,
    this.reason,
    this.savedTo,
  });

  factory BugReportResult.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return BugReportResult(
      id: r.stringOr('id', ''),
      queued: r.boolOr('queued', false),
      number: r.optInt('number'),
      url: r.optString('url'),
      reason: r.optString('reason'),
    );
  }

  final String id;
  final bool queued;
  final int? number;
  final String? url;

  /// Why a queued report waits (no connection, a refusal); older servers do
  /// not send it.
  final String? reason;

  /// The report went into a file, not to the server: where (the message of
  /// the saver).
  final String? savedTo;
}

/// Saves the file of «Зберегти у файл»; tests override it.
typedef BugReportFileSaver = Future<String> Function(
  String fileName,
  List<int> bytes, {
  String mimeType,
});

final bugReportFileSaverProvider = Provider<BugReportFileSaver>(
  (ref) => saveBytesFile,
);

/// Opens a link of the result; tests override it.
final bugReportLinkOpenerProvider = Provider<Future<bool> Function(String)>(
  (ref) => openExternalUrl,
);

/// «Повідомити про проблему»: «Що сталося», «Опис», the contact (when reports
/// go to the program's report server, [relay]), the screenshot taken before the
/// dialog opened and the switches for what is sent with it, «Додати технічний
/// журнал» and «Додати дані з бази» (off by default with [relay]: database data
/// is sent only when the user ticks it), with a view of everything that is
/// sent. Ctrl+Enter sends, and «Зберегти у файл» makes a ZIP to send by e-mail
/// without a network. After sending: «Повідомлення надіслано» or «Збережено,
/// надішлемо пізніше».
///
/// The fields are a [FormBuilder] on a [FormModel]. It is not a `FormDialog`,
/// which closes after saving; this dialog shows the result instead.
class BugReportDialog extends ConsumerStatefulWidget {
  const BugReportDialog({
    super.key,
    required this.screenshot,
    required this.collected,
    this.secretShown = false,
    this.secretReason,
    this.relay = false,
    this.email,
  });

  /// A PNG of the app taken before the dialog; `null` if none could be taken.
  final Uint8List? screenshot;

  /// No screenshot was taken: the screen showed a secret (the token of an
  /// agent, `ClientDiagnostics.showSecret`).
  final bool secretShown;

  /// The reason, in the words of whoever hid the screenshot
  /// (`ClientDiagnostics.showSecret` `reason`); `null` means the token of an
  /// agent.
  final String? secretReason;
  final BugReportContext collected;

  /// The reports go to the server of reports of the program
  /// (`bugReportsVia: RELAY`), not to a server of the team.
  final bool relay;

  /// Where to mail a report saved to a file (`bugReportEmail`).
  final String? email;

  @override
  ConsumerState<BugReportDialog> createState() => _BugReportDialogState();
}

class _BugReportDialogState extends ConsumerState<BugReportDialog> {
  late final List<FieldMeta> _fields = [
    const FieldMeta(
      name: 'title',
      label: 'Що сталося',
      kind: FieldKind.string,
      required: true,
      hint: 'Наприклад: не проводиться реалізація з податковою',
      constraints: FieldConstraints(maxLength: 200),
    ),
    const FieldMeta(
      name: 'description',
      label: 'Опис',
      kind: FieldKind.text,
      hint: 'Що робили, що очікували, що сталося',
      constraints: FieldConstraints(maxLength: 20000),
    ),
    if (widget.relay)
      const FieldMeta(
        name: 'contact',
        label: 'Контакт для відповіді',
        kind: FieldKind.string,
        hint: 'Пошта чи телефон, якщо хочете відповіді (необов\'язково)',
        constraints: FieldConstraints(maxLength: 200),
      ),
    FieldMeta(
      name: 'screenshot',
      label: widget.secretShown
          ? 'Додати знімок екрана '
                '(${widget.secretReason ?? 'на екрані був токен агента'} — '
                'знімок не зроблено)'
          : widget.screenshot == null
          ? 'Додати знімок екрана (не вдалося зробити)'
          : 'Додати знімок екрана',
      kind: FieldKind.bool_,
      readOnly: widget.screenshot == null,
    ),
    const FieldMeta(
      name: 'journal',
      label: 'Додати технічний журнал (виклики сервера без даних, помилки)',
      kind: FieldKind.bool_,
    ),
    const FieldMeta(
      name: 'data',
      label:
          'Додати дані з бази (організація, користувач, відкритий документ, '
          'що вводили)',
      kind: FieldKind.bool_,
    ),
  ];

  /// The switches in [values]: which parts of the context are sent.
  ({bool journal, bool data}) _parts(Map<String, Object?> values) =>
      (journal: values['journal'] != false, data: values['data'] == true);

  /// The context as sent with the switches in [values].
  JsonMap _context(Map<String, Object?> values) {
    final p = _parts(values);
    return widget.collected.forSending(journal: p.journal, data: p.data);
  }

  /// The last values sent or saved: «Зберегти звіт у файл» of a report that
  /// waits in the queue saves them.
  Map<String, Object?> _last = const {};

  /// The marks on the screenshot (in picture pixels). They are burned into the
  /// PNG that is sent, so the original is sent only when there are no marks.
  List<ScreenshotMark> _marks = const [];

  /// The screenshot to send: with the marks burned in at its full
  /// resolution, or as taken when there are none.
  Future<Uint8List> _withMarks(Uint8List shot) async {
    if (_marks.isEmpty) return shot;
    try {
      return await burnMarks(shot, _marks);
    } on Object catch (e) {
      ClientDiagnostics.instance.recordError('screenshot-marks', '$e');
      throw const UserError(
        'Не вдалося додати позначки до знімка екрана. Очистіть позначки або '
        'зніміть «Додати знімок екрана» і надішліть ще раз.',
      );
    }
  }

  /// «Позначити на знімку» opens the editor over the whole window; the marks
  /// are returned however it is closed.
  Future<void> _editMarks(Uint8List shot) async {
    final marks = await showMarkupEditor(context, png: shot, marks: _marks);
    if (!mounted) return;
    setState(() => _marks = marks);
  }

  static String _text(Map<String, Object?> values, String name) =>
      (values[name]?.toString() ?? '').trim();

  Future<BugReportResult> _send(Map<String, Object?> values) async {
    _last = values;
    // The report is sent even if the dialog is gone by then.
    final rpc = ref.read(rpcProvider);
    final shot = widget.screenshot;
    final png = values['screenshot'] == true && shot != null
        ? await _withMarks(shot)
        : null;
    final contact = _text(values, 'contact');
    final value = await rpc.call('bug.report', {
      'title': _text(values, 'title'),
      'description': _text(values, 'description'),
      if (contact.isNotEmpty) 'contact': contact,
      'includeData': _parts(values).data,
      if (png != null) 'screenshot': base64Encode(png),
      'context': _context(values),
      'source': BugReportSource.app.wire,
    });
    return BugReportResult.fromJson(asJsonMap(value));
  }

  /// «Зберегти у файл»: saves the same report as a ZIP in the downloads (the
  /// text, the context the switches allow, the screenshot), to send by e-mail.
  Future<BugReportResult> _saveFile(Map<String, Object?> values) async {
    _last = values;
    final saver = ref.read(bugReportFileSaverProvider);
    final shot = widget.screenshot;
    final png = values['screenshot'] == true && shot != null
        ? await _withMarks(shot)
        : null;
    final now = DateTime.now();
    final stamp = now
        .toIso8601String()
        .substring(0, 19)
        .replaceAll(RegExp('[-:]'), '')
        .replaceFirst('T', '-');
    final report = {
      'title': _text(values, 'title'),
      'description': _text(values, 'description'),
      'contact': _text(values, 'contact'),
      'includeData': _parts(values).data,
      'createdAt': now.toUtc().toIso8601String(),
      'context': _context(values),
    };
    final email = widget.email;
    final readme = [
      'Повідомлення про проблему в програмі chekchek ($stamp).',
      '',
      if (email != null && email.isNotEmpty)
        'Надішліть цей файл листом на $email.'
      else
        'Надішліть цей файл листом команді програми.',
      'У файлі: report.json — опис і технічні відомості'
          '${_parts(values).data ? ' з даними бази' : ' без даних бази'}'
          '${png != null ? ', screenshot.png — знімок екрана' : ''}.',
      '',
    ].join('\n');
    final zip = zipStored({
      'README.txt': utf8.encode(readme),
      'report.json': utf8.encode(
        const JsonEncoder.withIndent('  ').convert(report),
      ),
      'screenshot.png': ?png,
    }, now);
    final saved = await saver(
      'chekchek-report-$stamp.zip',
      zip,
      mimeType: 'application/zip',
    );
    return BugReportResult(id: '', queued: false, savedTo: saved);
  }

  @override
  Widget build(BuildContext context) => FormDialog<BugReportResult>(
    id: 'bug-report',
    title: 'Повідомити про проблему',
    icon: Icons.bug_report_outlined,
    fields: _fields,
    initial: {
      'screenshot': widget.screenshot != null,
      'journal': true,
      // With the program's report server, database data is sent only when the
      // user ticks it; a team's server takes everything.
      'data': !widget.relay,
    },
    saveLabel: 'Надіслати',
    saveIcon: Icons.send_outlined,
    save: _send,
    actions: [
      if (widget.relay)
        FormDialogAction(id: 'file', label: 'Зберегти у файл', save: _saveFile),
    ],
    below: (context, scope) {
      final shot = widget.screenshot;
      final parts = _parts(scope.values);
      return Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          if (scope.values['screenshot'] == true && shot != null)
            _Preview(
              png: shot,
              marks: _marks,
              onEdit: scope.busy ? null : () => unawaited(_editMarks(shot)),
            ),
          const SizedBox(height: DsSpace.sm),
          if (!widget.relay) const _Author(),
          _Collected(
            collected: widget.collected,
            journal: parts.journal,
            data: parts.data,
            relay: widget.relay,
          ),
          _Journal(sent: _context(scope.values)),
        ],
      );
    },
    changed: () => _marks.isNotEmpty,
    result: FormDialogResult(
      build: (context, r) => _done(r),
      actions: (context, r) => [
        if (_link(r) case final url?)
          TextButton.icon(
            key: const Key('bug-report-open'),
            onPressed: () =>
                unawaited(ref.read(bugReportLinkOpenerProvider)(url)),
            icon: const Icon(Icons.open_in_new),
            label: const Text('Відкрити повідомлення'),
          ),
        if (widget.relay && r.queued)
          TextButton.icon(
            key: const Key('bug-report-file'),
            onPressed: () => unawaited(_saveQueued(context)),
            icon: const Icon(Icons.download_outlined),
            label: const Text('Зберегти повідомлення у файл'),
          ),
      ],
    ),
  );

  /// «Зберегти звіт у файл» of a report that waits: the values it was sent
  /// with, the path in a snack.
  Future<void> _saveQueued(BuildContext context) async {
    try {
      final r = await _saveFile(_last);
      if (!mounted || !context.mounted) return;
      showInfoSnack(context, r.savedTo ?? '');
    } on Object catch (e) {
      if (!mounted || !context.mounted) return;
      showErrorSnack(context, e);
    }
  }

  /// The address of a sent report, to open.
  static String? _link(BugReportResult r) {
    final url = r.url;
    return !r.queued && r.number != null && url != null && url.isNotEmpty
        ? url
        : null;
  }

  Widget _done(BugReportResult r) {
    if (r.savedTo case final saved?) {
      final email = widget.email;
      return Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          const NoticeBanner(
            key: Key('bug-report-result'),
            tone: StatusTone.success,
            text: 'Повідомлення збережено у файл',
          ),
          const SizedBox(height: DsSpace.md),
          SelectableText(
            saved,
            key: const Key('bug-report-saved'),
            semanticsLabel: saved,
          ),
          const SizedBox(height: DsSpace.sm),
          Text(
            email != null && email.isNotEmpty
                ? 'Надішліть цей файл листом на $email.'
                : 'Надішліть цей файл листом команді програми.',
          ),
        ],
      );
    }
    final sent = !r.queued;
    final reason = r.reason;
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        NoticeBanner(
          key: const Key('bug-report-result'),
          tone: sent ? StatusTone.success : StatusTone.info,
          text: !sent
              ? 'Збережено, надішлемо пізніше'
              : r.number != null
              ? 'Повідомлення № ${r.number} надіслано'
              : 'Повідомлення надіслано',
        ),
        const SizedBox(height: DsSpace.md),
        Text(
          sent && widget.relay
              ? 'Дякуємо! Команда chekchek отримала опис і те, що ви '
                    'додали до нього.'
              : sent
              ? 'Дякуємо! Розробники побачать знімок екрана й усі дані, '
                    'потрібні, щоб відтворити проблему.'
              : reason == null || reason.isEmpty
              ? 'Зараз немає зв\'язку з сервером повідомлень. Повідомлення '
                    'збережено на цьому комп\'ютері й надішлеться саме, щойно '
                    'зв\'язок з\'явиться.'
              : 'Повідомлення збережено на цьому комп\'ютері й надішлеться '
                    'саме, щойно це стане можливим.',
        ),
        if (!sent && widget.relay) ...[
          const SizedBox(height: DsSpace.sm),
          const Text(
            'Не хочете чекати — збережіть повідомлення у файл і надішліть його '
            'листом.',
          ),
        ],
        if (!sent && reason != null && reason.isNotEmpty) ...[
          const SizedBox(height: DsSpace.sm),
          SelectableText(
            'Причина: $reason',
            semanticsLabel: 'Причина: $reason',
            key: const Key('bug-report-reason'),
          ),
        ],
        const SizedBox(height: DsSpace.sm),
        SelectableText(
          'Номер звіту: ${r.id}',
          semanticsLabel: 'Номер звіту: ${r.id}',
          style: DsText.captionMuted(context),
        ),
      ],
    );
  }
}

/// A small picture of the screenshot with its marks and «Позначити на
/// знімку»; a click on the picture opens the editor too.
class _Preview extends StatelessWidget {
  const _Preview({required this.png, required this.marks, this.onEdit});

  final Uint8List png;
  final List<ScreenshotMark> marks;
  final VoidCallback? onEdit;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    return Padding(
      padding: const EdgeInsets.only(top: DsSpace.xs),
      child: Wrap(
        spacing: DsSpace.lg,
        runSpacing: DsSpace.sm,
        crossAxisAlignment: WrapCrossAlignment.end,
        children: [
          MouseRegion(
            cursor: onEdit == null
                ? MouseCursor.defer
                : SystemMouseCursors.click,
            child: GestureDetector(
              onTap: onEdit,
              child: DecoratedBox(
                decoration: BoxDecoration(
                  border: Border.all(color: scheme.outlineVariant),
                  borderRadius: BorderRadius.circular(
                    DsShape.of(context).radiusControl,
                  ),
                ),
                child: Padding(
                  padding: const EdgeInsets.all(DsSpace.xxs),
                  child: SizedBox(
                    height: DsSize.screenshotPreview,
                    child: MarkedImage(
                      key: const Key('bug-report-preview'),
                      png: png,
                      marks: marks,
                      alignment: AlignmentDirectional.centerStart,
                    ),
                  ),
                ),
              ),
            ),
          ),
          OutlinedButton.icon(
            key: const Key('bug-report-markup'),
            onPressed: onEdit,
            icon: const Icon(Icons.draw_outlined),
            label: Text(
              marks.isEmpty
                  ? 'Позначити на знімку'
                  : 'Змінити позначки (${marks.length})',
            ),
          ),
        ],
      ),
    );
  }
}

/// «Від імені: …»: the GitHub account the issue is created under
/// (`bug.token.get`). Shows nothing while loading or when the server cannot
/// tell (an older server).
class _Author extends ConsumerWidget {
  const _Author();

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final state = ref.watch(bugTokenStateProvider).value;
    if (state == null) return const SizedBox.shrink();
    return Padding(
      padding: const EdgeInsets.only(bottom: DsSpace.xs),
      child: Text(
        'Від імені: ${state.authorLine}',
        key: const Key('bug-report-author'),
        style: DsText.captionMuted(context),
      ),
    );
  }
}

/// «Що буде надіслано»: the collected context as the switches allow it,
/// folded.
class _Collected extends StatelessWidget {
  const _Collected({
    required this.collected,
    required this.journal,
    required this.data,
    required this.relay,
  });

  final BugReportContext collected;
  final bool journal;
  final bool data;
  final bool relay;

  @override
  Widget build(BuildContext context) => ExpansionTile(
    key: const Key('bug-report-details'),
    tilePadding: EdgeInsets.zero,
    childrenPadding: const EdgeInsets.only(bottom: DsSpace.sm),
    expandedCrossAxisAlignment: CrossAxisAlignment.stretch,
    title: const Text('Що буде надіслано'),
    subtitle: Text(
      relay
          ? 'Повідомлення отримає лише команда chekchek. Знімок і журнал зберігаються '
                '90 днів, тоді видаляються'
          : 'Повідомлення бачать лише розробники: закритий репозиторій',
      style: DsText.captionMuted(context),
    ),
    children: [
      KeyValueList(
        key: const Key('bug-report-summary'),
        items: [
          for (final (label, value) in collected.summaryFor(
            journal: journal,
            data: data,
          ))
            KeyValue(
              label,
              label == 'Сервер додасть' && !relay
                  ? '$value, кінець журналу сервера'
                  : value,
            ),
        ],
      ),
    ],
  );
}

/// «Переглянути технічний журнал»: the context JSON exactly as it is sent,
/// collapsed.
class _Journal extends StatelessWidget {
  const _Journal({required this.sent});

  final JsonMap sent;

  @override
  Widget build(BuildContext context) => ExpansionTile(
    key: const Key('bug-report-journal'),
    tilePadding: EdgeInsets.zero,
    childrenPadding: const EdgeInsets.only(bottom: DsSpace.sm),
    expandedCrossAxisAlignment: CrossAxisAlignment.stretch,
    title: const Text('Переглянути технічний журнал'),
    children: [_JournalText(sent: sent)],
  );
}

/// The text of [_Journal], encoded only while it is open (a document can be
/// large, and the dialog rebuilds on every keystroke).
class _JournalText extends StatelessWidget {
  const _JournalText({required this.sent});

  final JsonMap sent;

  @override
  Widget build(BuildContext context) {
    final text = const JsonEncoder.withIndent('  ').convert(sent);
    return ConstrainedBox(
      constraints: const BoxConstraints(maxHeight: 240),
      child: SingleChildScrollView(
        child: SelectableText(
          text,
          key: const Key('bug-report-journal-text'),
          semanticsLabel: text,
          style: DsText.captionMuted(context),
        ),
      ),
    );
  }
}
