import 'dart:typed_data';

import 'package:oblik/core/ui/file_saver_browser.dart';

/// The browser of the web client with `blob:` addresses, tabs, downloads,
/// «Поділитися» and the window for a second tap recorded
/// (`WebFileBrowser` of the page).
class FakeFileBrowser implements FileBrowser {
  final urls = <String, Uint8List>{};
  final types = <String, String>{};
  final tabs = <String>[];
  final downloads = <(String, String)>[];
  final revoked = <String>[];

  /// «Поділитися»: the file name and the media type of each call.
  final shares = <(String, String)>[];
  final offers = <FileOffer>[];

  /// The browser opens new tabs (no pop-up blocker in the way).
  bool allowTabs = true;

  /// Whether `navigator.canShare` accepts files.
  bool shareSupported = false;

  /// What «Поділитися» answers.
  ShareOutcome shareOutcome = ShareOutcome.shared;

  @override
  String objectUrl(Uint8List bytes, {String type = 'application/pdf'}) {
    final url = 'blob:http://127.0.0.1:8080/${urls.length + 1}';
    urls[url] = bytes;
    types[url] = type;
    return url;
  }

  @override
  void revokeUrl(String url) => revoked.add(url);

  @override
  bool openTab(String url) {
    tabs.add(url);
    return allowTabs;
  }

  @override
  void download(String url, String fileName) => downloads.add((url, fileName));

  @override
  bool canShareFile(String fileName, String type) => shareSupported;

  @override
  Future<ShareOutcome> shareFile(
    Uint8List bytes,
    String fileName,
    String type,
  ) async {
    shares.add((fileName, type));
    return shareSupported ? shareOutcome : ShareOutcome.unsupported;
  }

  @override
  void offerFile(FileOffer offer) => offers.add(offer);

  /// The button labels of the last window that asked for a tap.
  List<String> get offerLabels => [
    for (final a in offers.last.actions) a.label,
  ];

  /// Taps the button [label] of the last window for a tap.
  void tapOffer(String label) =>
      offers.last.actions.firstWhere((a) => a.label == label).run();
}
