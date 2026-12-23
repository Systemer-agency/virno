import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/format/formatters.dart';
import '../../../core/models/models.dart';
import '../../../core/session.dart';
import '../../../core/ui/app_dialog/app_dialog.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/form_dialog/form_dialog.dart';
import '../regforms_filing.dart';

/// Asks for confirmation before removing the «подано» mark of [form]; the strip
/// and Ctrl+Enter in the reporting calendar ask the same question.
Future<bool> confirmFilingUnmark(
  BuildContext context, {
  required String form,
}) => showConfirmDialog(
  context,
  key: const Key('regforms-filing-unmark-confirm'),
  title: 'Зняти позначку «подано»?',
  message:
      '$form за період знову вважатиметься неподаним: календар і «Потребує '
      'уваги» знову нагадуватимуть про нього. Квитанції вивантажених файлів '
      'у журналі подань лишаються.',
  confirmLabel: 'Зняти позначку',
  destructive: true,
);

/// The filing state of a report, or of its declaration [document], as the
/// journal of submissions records it (`extra.filing` of a declaration, `filing`
/// of a period in `regforms.form.list`), with the accountant's mark: «Позначити
/// поданим…» (asks for the date and the receipt) and «Зняти позначку» (after a
/// confirmation). The client shows what the server judged and derives no state.
class RegFilingStrip extends ConsumerWidget {
  const RegFilingStrip({
    super.key,
    required this.org,
    required this.filing,
    required this.onChanged,
    this.document,
    this.documentFiled = false,
    this.superseded = false,
    this.canMark = true,
  });

  final String org;
  final RegFilingState filing;

  /// The declaration document the strip is shown on (with its own mark).
  final String? document;

  /// The [document] itself is marked filed.
  final bool documentFiled;

  /// A later filed document of the period corrects the [document].
  final bool superseded;

  /// The document can be marked filed (it is posted).
  final bool canMark;

  /// The journal changed: the caller reloads what shows the state.
  final VoidCallback onChanged;

  /// Whether the mark is set, so the strip unmarks rather than marks: the
  /// document's own mark if there is a document, otherwise the report's.
  bool get _marked => document != null ? documentFiled : filing.marked;

  String get _text {
    final f = filing;
    final parts = <String>[
      'Стан подання: ${f.label}',
      if (f.filedOn case final d?) 'від ${Fmt.date(d)}',
      if (f.receipt case final r? when r.isNotEmpty) 'квитанція № $r',
      if (f.filedBy case final o?) o.text,
      if (f.kind == RegformFilingKind.exported && f.exportedOn != null)
        'XML вивантажено ${Fmt.date(f.exportedOn)}, квитанцію не відмічено',
      if (document != null && f.isFiled && !documentFiled)
        'цей документ поданим не позначено',
      if (superseded) 'пізніший поданий документ періоду його виправляє',
    ];
    return parts.join(' · ');
  }

  Future<void> _mark(BuildContext context, WidgetRef ref) async {
    final today = ref.read(businessTodayProvider);
    final api = ref.read(regFilingApiProvider);
    final marked = await showAppDialog<RegFilingState>(
      context,
      builder: (_) => FormDialog<RegFilingState>(
        id: 'regforms-filing-mark',
        title: document != null
            ? 'Позначити документ поданим'
            : 'Позначити звіт поданим',
        saveLabel: 'Позначити',
        message:
            'Програма звітів не подає: позначте, що ${filing.form} за '
            'період подано в програмі подання, кабінеті платника чи на '
            'папері. Дата подання — з першої квитанції, реєстраційний номер — з '
            'другої (про прийняття).',
        initial: {'filedOn': today},
        fields: const [
          FieldMeta(
            name: 'filedOn',
            label: 'Дата подання',
            kind: FieldKind.date,
            required: true,
          ),
          FieldMeta(
            name: 'receipt',
            label: 'Реєстраційний номер квитанції',
            kind: FieldKind.string,
          ),
        ],
        save: (values) => api.set(
          org: org,
          form: filing.form,
          period: filing.period,
          key: filing.key,
          document: document,
          filed: true,
          filedOn: values['filedOn'] as String?,
          receipt: (values['receipt'] as String?)?.trim(),
        ),
      ),
    );
    if (marked != null) onChanged();
  }

  Future<void> _unmark(BuildContext context, WidgetRef ref) async {
    final api = ref.read(regFilingApiProvider);
    if (!await confirmFilingUnmark(context, form: filing.form)) return;
    await api.set(
      org: org,
      form: filing.form,
      period: filing.period,
      key: filing.key,
      document: document,
      filed: false,
    );
    onChanged();
  }

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    // A report filed by a receipt or the opening data needs no mark; a document
    // is marked on its own.
    final showMark =
        !_marked &&
        canMark &&
        !superseded &&
        (document != null || !filing.isFiled);
    return NoticeBanner(
      key: const Key('regforms-filing-strip'),
      tone: filing.kind.tone,
      icon: filing.isFiled ? Icons.verified_outlined : Icons.outbox_outlined,
      strip: true,
      text: _text,
      actions: [
        if (_marked)
          TextButton.icon(
            key: const Key('regforms-filing-unmark'),
            onPressed: () => unawaited(_unmark(context, ref)),
            icon: const Icon(Icons.undo),
            label: const Text('Зняти позначку'),
          )
        else if (showMark)
          TextButton.icon(
            key: const Key('regforms-filing-mark'),
            onPressed: () => unawaited(_mark(context, ref)),
            icon: const Icon(Icons.task_alt),
            label: Text(
              document != null ? 'Позначити поданою…' : 'Позначити поданим…',
            ),
          ),
      ],
    );
  }
}
