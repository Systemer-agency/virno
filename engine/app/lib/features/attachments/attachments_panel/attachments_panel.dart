import 'dart:async';

import 'package:file_selector/file_selector.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/format/formatters.dart';
import '../../../core/ui/actions/action_buttons/action_buttons.dart';
import '../../../core/ui/actions/action_host/action_host.dart';
import '../../../core/ui/actions/app_action.dart';
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/actions/run_action.dart';
import '../../../core/ui/async_view/async_view.dart';
import '../../../core/ui/dense_table/dense_table.dart';
import '../../../core/ui/ds/ds.dart';
import '../attachment_platform.dart';
import '../attachment_viewer/attachment_viewer.dart';
import '../attachments_api.dart';

/// Chooses files in the system dialog; tests replace it.
typedef FileChooser = Future<List<PickedFile>> Function(
  List<String> extensions,
);

/// The file chooser of the system (`file_selector`): several files of the
/// allowed extensions.
Future<List<PickedFile>> chooseFiles(List<String> extensions) async {
  final files = await openFiles(
    acceptedTypeGroups: [
      XTypeGroup(
        label: 'Скани й документи',
        extensions: extensions.isEmpty ? null : extensions,
      ),
    ],
  );
  return [for (final f in files) PickedFile(f.name, await f.readAsBytes())];
}

/// The file chooser the panels use ([chooseFiles]; a test sets its own).
final fileChooserProvider = Provider<FileChooser>((ref) => chooseFiles);

/// Ids of the panel actions (`action-attachment.<id>`).
abstract final class AttachmentActionIds {
  static const add = 'attachment.add';
  static const open = 'attachment.open';
  static const save = 'attachment.save';
  static const markDeletion = 'attachment.markDeletion';
}

/// The «Файли» tab of a document or a catalog item that keeps files
/// (`attachments` of its type): the files of the object and, for a document,
/// those of its contract («з договору»).
///
/// Keyboard: Ins adds files (the system chooser), Enter / F2 opens the file in
/// the program (an image, a PDF) or saves it, Del marks it for deletion or
/// clears the mark (asks first), «Зберегти» saves it to disk. Web: files
/// dragged from the file manager can be dropped on the panel. For an object not
/// saved yet, «Додати» saves it first ([ensureOwner]).
class AttachmentsPanel extends ConsumerStatefulWidget {
  const AttachmentsPanel({
    super.key,
    required this.owner,
    this.ensureOwner,
    this.readOnly = false,
    this.title = 'Файли',
    this.focusNode,
  });

  /// The id of the document or catalog item; `null` if it is not saved yet.
  final String? owner;

  /// Saves the object and returns its id (`null` if it was not saved: an error,
  /// a rejection). Without it, a new object says to save it first.
  final Future<String?> Function()? ensureOwner;

  /// No adding files and no marks (a service document).
  final bool readOnly;
  final String title;
  final FocusNode? focusNode;

  @override
  ConsumerState<AttachmentsPanel> createState() => _AttachmentsPanelState();
}

class _AttachmentsPanelState extends ConsumerState<AttachmentsPanel> {
  int _selected = 0;
  bool _dropHover = false;
  final _host = GlobalKey<ActionHostState>();

  Attachment? _current(List<Attachment> rows) =>
      rows.isEmpty ? null : rows[_selected.clamp(0, rows.length - 1)];

  Future<String?> _add(AttachmentList? list, [List<PickedFile>? given]) async {
    final limits = list?.limits ?? const AttachmentLimits();
    // Reads the API before the awaits, because saving a new object may replace
    // the page and this panel with it. The upload goes on, and the new panel
    // reloads when the files change in the feed (`changes.since`).
    final api = ref.read(attachmentsApiProvider);
    final files =
        given ?? await ref.read(fileChooserProvider)(limits.extensions);
    if (files.isEmpty) return null;
    final refused = [
      for (final f in files)
        if (limits.extensions.isNotEmpty && !limits.allows(f.name))
          '«${f.name}» — такий тип не прикріплюється'
        else if (f.bytes.length > limits.maxBytes)
          '«${f.name}» більший за ${limits.maxLabel}',
    ];
    if (refused.isNotEmpty) {
      throw AttachmentRefused(
        'Файли не додано: ${refused.join('; ')}. Дозволено: '
        '${limits.extensions.join(', ')}; до ${limits.maxLabel} кожен.',
      );
    }
    var owner = widget.owner;
    if (owner == null) {
      owner = await widget.ensureOwner?.call();
      if (owner == null) return null;
    }
    final added = <Attachment>[];
    // Makes one call per batch the server accepts; a scan is usually one file.
    for (var i = 0; i < files.length; i += limits.maxFiles) {
      final end = (i + limits.maxFiles).clamp(0, files.length);
      added.addAll(await api.create(owner, files.sublist(i, end)));
    }
    if (mounted) ref.invalidate(attachmentListProvider(owner));
    return added.length == 1
        ? 'Файл «${added.single.name}» прикріплено'
        : 'Прикріплено файлів: ${added.length}';
  }

  Future<String?> _toggleMark(Attachment file) async {
    final updated = await ref
        .read(attachmentsApiProvider)
        .markDeleted(file.id, mark: !file.deletionMark);
    if (mounted && widget.owner != null) {
      ref.invalidate(attachmentListProvider(widget.owner!));
    }
    return updated.deletionMark
        ? 'Файл «${file.name}» позначено на вилучення: він лишається в базі'
        : 'З файлу «${file.name}» знято позначку';
  }

  List<AppAction> _actions(AttachmentList? list) {
    final rows = list?.items ?? const <Attachment>[];
    final current = _current(rows);
    final canAdd =
        !widget.readOnly &&
        (widget.owner != null || widget.ensureOwner != null) &&
        (list?.addable ?? widget.owner == null);
    final addReason = widget.readOnly
        ? 'Службовий документ: файли не прикріплюються'
        : widget.owner == null && widget.ensureOwner == null
        ? withHostKey(context, 'Спершу запишіть об\'єкт', AppCommands.save)
        : list?.addHint;
    final inherited = current?.source;
    return [
      AppAction(
        id: AttachmentActionIds.add,
        label: widget.owner == null ? 'Записати й додати файл' : 'Додати файл',
        icon: Icons.attach_file,
        shortcut: AppCommands.create,
        enabled: canAdd,
        disabledReason: canAdd ? null : addReason,
        hint:
            'Скан PDF, зображення, документ Word / Excel, підпис КЕП — до '
            '${list?.limits.maxLabel ?? '20 МБ'}'
            '${FileDropRegion.supported ? '; або перетягніть файли сюди' : ''}',
        run: () => _add(list),
      ),
      AppAction(
        id: AttachmentActionIds.open,
        label: 'Відкрити',
        icon: Icons.visibility_outlined,
        shortcut: AppCommands.open,
        enabled: current != null,
        disabledReason: 'Файлів немає',
        run: () => openAttachment(context, ref, current!),
      ),
      AppAction(
        id: AttachmentActionIds.save,
        label: 'Зберегти на диск',
        icon: Icons.download,
        enabled: current != null,
        disabledReason: 'Файлів немає',
        run: () => saveAttachment(ref, current!),
      ),
      AppAction(
        id: AttachmentActionIds.markDeletion,
        label: current?.deletionMark ?? false
            ? 'Зняти позначку'
            : 'Позначити на вилучення',
        icon: Icons.delete_outline,
        shortcut: AppCommands.markDeletion,
        destructive: !(current?.deletionMark ?? false),
        enabled: current != null && inherited == null && !widget.readOnly,
        disabledReason: current == null
            ? 'Файлів немає'
            : inherited != null
            ? 'Файл ${inherited.label} «${inherited.name}»: його змінюють у '
                  'картці ${inherited.label.replaceFirst('з ', '')}'
            : 'Службовий документ: файли не змінюються',
        confirm: current == null || current.deletionMark
            ? null
            : 'Позначити файл «${current.name}» на вилучення? Файл лишиться '
                  'в базі, позначку можна зняти.',
        run: () => _toggleMark(current!),
      ),
    ];
  }

  List<GridColumn<Attachment>> get _columns => [
    GridColumn<Attachment>(
      id: 'name',
      label: 'Файл',
      flex: 4,
      value: (f) => f.name,
      builder: (context, f) => Row(
        children: [
          Icon(
            f.isPdf
                ? Icons.picture_as_pdf_outlined
                : f.isImage
                ? Icons.image_outlined
                : Icons.insert_drive_file_outlined,
            size: DsSize.iconSm,
          ),
          const SizedBox(width: DsSpace.xs),
          Expanded(child: Text(f.name, overflow: TextOverflow.ellipsis)),
        ],
      ),
    ),
    GridColumn<Attachment>(
      id: 'sizeLabel',
      role: ColumnRole.amount,
      label: 'Розмір',
      value: (f) => f.sizeLabel,
      sortValue: (f) => f.size,
    ),
    GridColumn<Attachment>(
      id: 'source',
      label: 'Звідки',
      flex: 2,
      value: (f) => switch (f.source) {
        final s? => '${s.label}: ${s.name}',
        null => '',
      },
    ),
    GridColumn<Attachment>(
      id: 'createdBy',
      label: 'Додав',
      flex: 2,
      value: (f) => f.createdBy,
    ),
    GridColumn<Attachment>(
      id: 'createdAt',
      role: ColumnRole.code,
      label: 'Додано',
      value: (f) => Fmt.dateTime(f.createdAt),
      sortValue: (f) => f.createdAt,
    ),
  ];

  Future<void> _dropped(AttachmentList? list, List<PickedFile> files) async {
    _host.currentState?.update(_actions(list));
    // Takes the same path as Ins: the checks, with errors in a snack bar.
    await runAction(
      context,
      AppAction(
        id: AttachmentActionIds.add,
        label: 'Додати файл',
        run: () => _add(list, files),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final owner = widget.owner;
    final value = owner == null
        ? null
        : ref.watch(attachmentListProvider(owner));
    final list = value?.value;
    final rows = list?.items ?? const <Attachment>[];
    final scheme = Theme.of(context).colorScheme;
    final count = rows.isEmpty ? '' : ' (${rows.length})';
    final table = owner == null
        ? Padding(
            padding: const EdgeInsets.all(DsSpace.md),
            child: NoticeBanner(
              key: const Key('attachments-not-saved'),
              tone: StatusTone.neutral,
              dense: true,
              text: widget.ensureOwner == null
                  ? '${withHostKey(context, 'Запишіть об\'єкт', AppCommands.save)}, '
                        'щоб прикріпити файли'
                  : 'Файли прикріплюються до записаного об\'єкта: '
                        '${AppCommands.withKey(context, '«Записати й додати файл»', AppCommands.create)} '
                        'спершу запише його',
            ),
          )
        : AsyncView<AttachmentList>(
            value: value!,
            compact: true,
            onRetry: () => ref.invalidate(attachmentListProvider(owner)),
            data: (l) => DenseTable<Attachment>(
              key: const Key('attachments-table'),
              semanticsId: 'grid:attachments',
              focusNode: widget.focusNode,
              columns: _columns,
              rows: l.items,
              rowKey: (f) => f.id,
              sortPrefsId: 'attachments',
              initialSelected: _selected,
              emptyText: FileDropRegion.supported
                  ? 'Файлів немає. '
                        '${AppCommands.withKey(context, 'Додайте скан', AppCommands.create)} '
                        'або перетягніть файли сюди.'
                  : 'Файлів немає. '
                        '${AppCommands.withKey(context, 'Додайте скан', AppCommands.create)}.',
              rowTextStyle: (context, f) =>
                  f.deletionMark ? GridStyle.of(context).deletedRowText : null,
              onSelectionChanged: (i, _) {
                _selected = i;
                _host.currentState?.update(_actions(l));
                setState(() {});
              },
              onActivate: (i, _) {
                _selected = i;
                unawaited(_host.currentState?.run(AttachmentActionIds.open));
              },
            ),
          );
    return ActionHost(
      key: _host,
      actions: _actions(list),
      child: FileDropRegion(
        enabled: !widget.readOnly && (list?.addable ?? owner == null),
        onHover: (v) => setState(() => _dropHover = v),
        onFiles: (files) => unawaited(_dropped(list, files)),
        child: DecoratedBox(
          key: const Key('attachments-panel'),
          decoration: BoxDecoration(
            border: _dropHover
                ? Border.all(color: scheme.primary, width: 2)
                : null,
          ),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Padding(
                padding: const EdgeInsets.fromLTRB(
                  DsSpace.xl,
                  DsSpace.md,
                  DsSpace.xl,
                  DsSpace.xs,
                ),
                child: Row(
                  children: [
                    Expanded(
                      child: Text(
                        '${widget.title}$count',
                        style: SectionTitle.styleOf(context),
                        overflow: TextOverflow.ellipsis,
                      ),
                    ),
                    const ActionButtons(),
                  ],
                ),
              ),
              if (_dropHover)
                const Padding(
                  padding: EdgeInsets.symmetric(horizontal: DsSpace.xl),
                  child: NoticeBanner(
                    key: Key('attachments-drop-hint'),
                    tone: StatusTone.info,
                    dense: true,
                    text: 'Відпустіть файли, щоб прикріпити їх',
                  ),
                ),
              Expanded(child: table),
            ],
          ),
        ),
      ),
    );
  }
}

/// Files the client refuses before sending them (type, size).
class AttachmentRefused implements Exception {
  const AttachmentRefused(this.message);

  final String message;

  @override
  String toString() => message;
}
