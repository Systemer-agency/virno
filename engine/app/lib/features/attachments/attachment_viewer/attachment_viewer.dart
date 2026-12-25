import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/format/formatters.dart';
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/app_dialog/app_dialog.dart';
import '../../../core/ui/async_view/async_view.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/error_view/error_view.dart';
import '../../../core/ui/file_saver.dart';
import '../../../core/ui/open_target.dart';
import '../attachment_platform.dart';
import '../attachments_api.dart';

/// The bytes of a file, read once per opened viewer.
final _fileProvider = FutureProvider.autoDispose.family<AttachmentFile, String>(
  (ref, id) => ref.watch(attachmentsApiProvider).get(id),
);

/// Opens [file] in the program: an image or a PDF in the viewer dialog; other
/// types are saved (web: downloaded) because the program has no viewer for
/// them. A program or a script ([isProgramFile]) is only saved, with a warning.
Future<String?> openAttachment(
  BuildContext context,
  WidgetRef ref,
  Attachment file,
) async {
  if (isProgramFile(file.name)) {
    final saved = await saveAttachment(ref, file);
    return '$programFileWarning. $saved';
  }
  if (file.viewable) {
    await showAppDialog<void>(
      context,
      builder: (_) => AttachmentViewer(file: file),
    );
    return null;
  }
  return saveAttachment(ref, file);
}

/// Saves a file under its name and returns the message; tests override it.
typedef AttachmentSaver = Future<String> Function(
  String fileName,
  List<int> bytes, {
  String mimeType,
});

final attachmentSaverProvider = Provider<AttachmentSaver>(
  (ref) => saveBytesFile,
);

/// Saves [file] to the disk (web: the browser downloads it).
Future<String> saveAttachment(WidgetRef ref, Attachment file) async {
  final saver = ref.read(attachmentSaverProvider);
  final loaded = await ref.read(attachmentsApiProvider).get(file.id);
  return saver(file.name, loaded.bytes, mimeType: file.mime);
}

/// The viewer of an attached image or PDF: the whole dialog shows the file,
/// with «Зберегти» (Ctrl+S) and «Закрити» (Esc). The mouse wheel or a pinch
/// zooms an image; a PDF is shown by the browser's viewer (web) or opened in
/// the system one (desktop).
class AttachmentViewer extends ConsumerWidget {
  const AttachmentViewer({super.key, required this.file});

  final Attachment file;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final value = ref.watch(_fileProvider(file.id));
    Future<void> save() async {
      try {
        final message = await saveAttachment(ref, file);
        if (context.mounted) showInfoSnack(context, message);
      } on Object catch (e) {
        if (context.mounted) showErrorSnack(context, e);
      }
    }

    final who = [
      file.sizeLabel,
      if (file.createdBy.isNotEmpty) 'додав ${file.createdBy}',
      if (file.createdAt.isNotEmpty) Fmt.dateTime(file.createdAt),
      if (file.source case final s?) '${s.label} «${s.name}»',
    ].join(' · ');
    return AppDialog(
      key: const Key('attachment-viewer'),
      semanticsId: 'dialog:attachmentViewer',
      title: file.name,
      size: DialogSize.full,
      dismiss: DialogDismiss.close,
      scrollable: false,
      padded: false,
      footer: Text(who, style: Theme.of(context).textTheme.bodySmall),
      actions: [
        CallbackShortcuts(
          bindings: {AppCommands.save: () => unawaited(save())},
          child: OutlinedButton.icon(
            key: const Key('attachment-viewer-save'),
            onPressed: () => unawaited(save()),
            icon: const Icon(DsIcons.download, size: DsSize.iconSm),
            label: KeyLabel(
              AppCommands.withKey(context, 'Зберегти', AppCommands.save),
            ),
          ),
        ),
      ],
      child: CallbackShortcuts(
        bindings: {AppCommands.save: () => unawaited(save())},
        child: Focus(
          autofocus: true,
          child: AsyncView<AttachmentFile>(
            value: value,
            onRetry: () => ref.invalidate(_fileProvider(file.id)),
            data: (loaded) => _content(context, loaded),
          ),
        ),
      ),
    );
  }

  Widget _content(BuildContext context, AttachmentFile loaded) {
    if (file.isImage) {
      return ColoredBox(
        color: Theme.of(context).colorScheme.surfaceContainerLow,
        child: InteractiveViewer(
          key: const Key('attachment-viewer-image'),
          maxScale: 8,
          child: Center(
            child: Image.memory(
              loaded.bytes,
              fit: BoxFit.contain,
              semanticLabel: file.name,
              errorBuilder: (_, _, _) => const EmptyState(
                message:
                    'Зображення не вдалося показати. Збережіть файл і '
                    'відкрийте його іншою програмою.',
              ),
            ),
          ),
        ),
      );
    }
    final frame = pdfFrame(
      loaded.bytes,
      key: const Key('attachment-viewer-pdf'),
    );
    if (frame != null) return frame;
    return Center(
      child: Padding(
        padding: const EdgeInsets.all(DsSpace.xl),
        child: NoticeBanner(
          key: const Key('attachment-viewer-external'),
          tone: StatusTone.neutral,
          text: externalPdfNote,
          actions: [
            TextButton(
              key: const Key('attachment-viewer-open'),
              onPressed: () async {
                final message = await openWithSystem(
                  file.id,
                  file.name,
                  loaded.bytes,
                  file.mime,
                );
                if (context.mounted) showInfoSnack(context, message);
              },
              child: const Text('Відкрити програмою перегляду'),
            ),
          ],
        ),
      ),
    );
  }
}
