/// What the helper takes from the browser: a smaller photo, files pasted from
/// the clipboard, the recognition of speech. The desktop program has none of it.
library;

export 'helper_device_io.dart'
    if (dart.library.js_interop) 'helper_device_web.dart';
