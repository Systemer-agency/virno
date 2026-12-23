import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../core/json.dart';
import '../../core/models/models.dart';
import '../../core/providers.dart';
import '../../core/ui/ds/ds.dart';
import '../../core/ui/error_view/error_view.dart';
import 'pdf_opener.dart';
import 'pdf_platform.dart';
import 'print_intent.dart';

export 'pdf_opener.dart';
export 'print_intent.dart' show PrintIntent, offerPdfSave;

/// How print forms are shown on this platform. Tests override it. The PDF
/// comes over RPC with the session's token on every platform.
final pdfOpenerProvider = Provider<PdfOpener>(
  (ref) => platformPdfOpener(api: ref.watch(apiProvider)),
);

/// Opens [target] with [opener] and reports the outcome in a snack bar of
/// [context]'s messenger (captured up front: the page may be replaced
/// meanwhile, e.g. after the first save of a document).
///
/// A print started by «Зберегти PDF» ([PrintIntent.saving]) saves the file
/// when [opener] can ([SavablePdfOpener]); a form opened in a browser tab
/// offers «Зберегти PDF» in its snack bar.
Future<void> openPrintForm(
  BuildContext context,
  PdfOpener opener,
  PrintTarget target,
) async {
  final snack = SnackHost.of(context);
  try {
    if (opener is SavablePdfOpener) {
      if (PrintIntent.isSave) {
        snack?.show(await opener.save(target), replace: true);
        return;
      }
      final opened = await opener.openSavable(target);
      final label = opened.saveLabel;
      snack?.show(
        opened.message,
        replace: true,
        action: label == null
            ? null
            : SnackAction(label, () => snack.show(opened.save())),
      );
      return;
    }
    final message = await opener.open(target);
    // The result supersedes a notice shown meanwhile («Документ записано»).
    snack?.show(message, replace: true);
  } on PdfPopupBlocked catch (e) {
    snack?.show(
      e.message,
      tone: StatusTone.warning,
      replace: true,
      action: SnackAction('Відкрити', () {
        // The action hides its own snack bar after this callback, so the new
        // one is queued after it rather than shown with `replace`, which would
        // get the new one hidden instead.
        if (e.retry()) return;
        final save = e.save;
        if (save != null) {
          snack.show(
            e.notice == null
                ? 'Браузер знову заблокував вкладку. Збережіть PDF і '
                      'відкрийте його з завантажень'
                : 'Переглядач не відкрився. «${e.saveLabel}» — зберегти, '
                      'надрукувати чи надіслати PDF',
            tone: StatusTone.warning,
            action: SnackAction(e.saveLabel, () => snack.show(save())),
          );
        } else {
          snack.show('Адреса друкованої форми: ${e.uri}', selectable: true);
        }
      }),
    );
  } on PdfOpenFailure catch (e) {
    snack?.show(e.message, tone: StatusTone.error, replace: true);
  } on Object catch (e) {
    snack?.show(errorSnackText(e), tone: StatusTone.error, replace: true);
  }
}

/// Mixin for pages with a print command: guards against double starts and
/// exposes [printing] for the button.
mixin PrintingState<T extends ConsumerStatefulWidget> on ConsumerState<T> {
  bool _printing = false;

  bool get printing => _printing;

  /// Prints [target]; ignored while a previous print is still running.
  Future<void> printTarget(PrintTarget target) async {
    if (_printing) return;
    final opener = ref.read(pdfOpenerProvider);
    setState(() => _printing = true);
    try {
      await openPrintForm(context, opener, target);
    } finally {
      if (mounted) setState(() => _printing = false);
    }
  }
}

/// Print forms that apply to a saved document (`print.form.list {document}`): a
/// form may not apply to a particular document of its type (a disposal by sale
/// has no write-off act ОЗ-3). Keyed by the document id and a revision of the
/// document form, so a changed document is queried again. `null` while loading
/// or when the server cannot tell: the menu then shows the forms of the type.
final documentPrintFormsProvider = FutureProvider.autoDispose
    .family<List<PrintFormMeta>?, (String, int)>((ref, key) async {
      try {
        return await ref.watch(apiProvider).printForms(docId: key.$1);
      } on Object {
        return null;
      }
    });

/// Print forms of the items of a catalog type (`print.form.list {catalogType}`);
/// empty when the type has none or the server cannot tell.
final catalogPrintFormsProvider = FutureProvider.autoDispose
    .family<List<PrintFormMeta>, String>((ref, type) async {
      try {
        final list = asJsonList(
          await ref.watch(apiProvider).rpc.call('print.form.list', {
            'catalogType': type,
          }),
        );
        return [
          for (final j in list)
            if (j is Map) PrintFormMeta.fromJson(asJsonMap(j)),
        ];
      } on Object {
        return const [];
      }
    });
