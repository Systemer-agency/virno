import '../../core/api/ledger_api.dart';
import '../../core/ui/file_saver_web.dart';
import '../../core/ui/pwa/app_window.dart';
import 'pdf_opener.dart';

/// Web: the PDF comes over RPC and goes wherever this window shows a PDF
/// ([BlobPdfOpener]): a `blob:` tab in the browser's viewer, with «Зберегти
/// PDF» saving under the server's file name; the system viewer and «Поділитися»
/// in an iOS app window; a download on Android.
PdfOpener platformPdfOpener({required LedgerApi api}) => BlobPdfOpener(
  api: api,
  browser: const WebFileBrowser(),
  window: probeAppWindow,
);
