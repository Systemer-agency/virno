/// The formats of files the client writes or reads itself (a report as CSV, the
/// rates of the НБУ as JSON, XML or CSV). Not a server list: each format's
/// name, extension and media type are derived from the Dart name of the value.
library;

import '../wire_enum.dart';

/// A format of a file the client writes or reads itself.
enum FileFormat {
  /// Comma-separated values.
  csv('text/csv'),

  /// JSON.
  json('application/json'),

  /// XML.
  xml('application/xml');

  const FileFormat(this.mimeType);

  /// The media type of a file of the format (`text/csv`).
  final String mimeType;

  /// The extension of a file name, without the dot (`csv`).
  String get extension => name;

  /// The format name as shown to users on a button (`CSV`).
  String get label => upperSnake(name);

  /// [base] with the format's extension (`trial_balance.csv`).
  String fileName(String base) => '$base.$extension';
}
