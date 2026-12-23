/// Opens an external address (a norm on zakon.rada.gov.ua, the help in a
/// separate tab): a new browser tab on web, the default browser on desktop.
library;

import 'package:flutter_riverpod/flutter_riverpod.dart';

import 'url_opener_io.dart' if (dart.library.js_interop) 'url_opener_web.dart';

export 'url_opener_io.dart' if (dart.library.js_interop) 'url_opener_web.dart';

/// Opens an external address; `false` when it could not. Tests override it
/// with a fake that records the address.
final urlOpenerProvider = Provider<Future<bool> Function(String)>(
  (ref) => openExternalUrl,
);
