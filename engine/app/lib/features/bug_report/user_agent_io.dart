import 'dart:io';

/// The operating system of the desktop client.
String clientUserAgent() =>
    '${Platform.operatingSystem} ${Platform.operatingSystemVersion}';
