import 'dart:async';

import 'package:flutter/foundation.dart';

/// «Зберегти PDF» in the print menu (web): a print that the page starts inside
/// [saving] saves the file under its name instead of opening a tab.
///
/// Pages print with `PrintButton`'s `onPrint(form)`, which knows only the form;
/// the page builds the target and may first ask to save the document (an
/// awaited dialog). A zone value follows this whole asynchronous chain to
/// `openPrintForm`, so the pages need no changes.
abstract final class PrintIntent {
  static const _key = #oblikPrintSave;

  /// Runs [print] so that the print it starts saves the file; its result
  /// (the future of the page's print) is returned.
  static R saving<R>(R Function() print) =>
      runZoned(print, zoneValues: {_key: true});

  /// Whether the current print was started by [saving].
  static bool get isSave => Zone.current[_key] == true;
}

/// For tests: `true` or `false` shows or hides «Зберегти PDF» in the print
/// menu; with `null` the platform decides (the web client only).
@visibleForTesting
bool? debugOfferPdfSave;

/// Whether the print menu has «Зберегти PDF»: the web client does, where the
/// browser's viewer saves a `blob:` tab under a name it picks itself.
bool get offerPdfSave => debugOfferPdfSave ?? kIsWeb;
