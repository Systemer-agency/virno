// Writes lib/core/models/server_enums.g.dart from the rpc.discover document
// (tool/server_enums/generate.dart says what and why).
//
// Usage, from engine/app/:
//   dart run tool/server_enums.dart            rewrite the generated file
//   dart run tool/server_enums.dart --check    exit 1 when it is out of date
//   dart run tool/server_enums.dart --in <openrpc.json>
// The document is ../docs/api/openrpc.json (`ledgerd api-docs`) unless --in
// names another one.
import 'dart:io';

import 'server_enums/generate.dart';

void main(List<String> args) {
  final check = args.contains('--check');
  final at = args.indexOf('--in');
  final input = at >= 0 && at + 1 < args.length ? args[at + 1] : discoverPath;
  final doc = File(input);
  if (!doc.existsSync()) {
    stderr.writeln('server_enums: no $input — run `ledgerd api-docs` first');
    exitCode = 2;
    return;
  }
  final text = generateServerEnumsFromJson(doc.readAsStringSync());
  final out = File(generatedPath);
  final current = out.existsSync() ? out.readAsStringSync() : null;
  if (check) {
    if (current != text) {
      stderr.writeln(
        'server_enums: $generatedPath is not the enums of $input — '
        'run: cd app && dart run tool/server_enums.dart',
      );
      exitCode = 1;
    }
    return;
  }
  if (current != text) out.writeAsStringSync(text);
  stdout.writeln(
    'server_enums: $generatedPath — '
    '${current == text ? 'current' : 'written'}',
  );
}
