import 'dart:convert';
import 'dart:io';

import '../../core/ui/actions/app_commands.dart';
import '../../core/ui/system_open_io.dart';

/// Writes [html] to a temporary file and opens it with the desktop's
/// default handler ([openWithDefaultApp]).
Future<String> printHtml(String html) async {
  final dir = await Directory.systemTemp.createTemp('chekchek-print-');
  final file = File('${dir.path}${Platform.pathSeparator}report.html');
  await file.writeAsString(html, encoding: utf8, flush: true);
  if (await openWithDefaultApp(file.path)) {
    return 'Друкована форма відкрита в браузері — надрукуйте її '
        '(${AppCommands.hint(AppCommands.print)})';
  }
  return 'Друковану форму збережено: ${file.path}. Відкрийте її в браузері '
      'і надрукуйте (${AppCommands.hint(AppCommands.print)})';
}
