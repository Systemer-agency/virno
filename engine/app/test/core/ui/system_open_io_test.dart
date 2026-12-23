import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/ui/system_open_io.dart';
import 'package:oblik/core/ui/url_opener_io.dart';

import 'open_target_test.dart' show hostileNames;

/// What the launcher asked the system for.
class _Calls {
  final runs = <(String, List<String>)>[];
  final shell = <String>[];

  Future<int> run(String exe, List<String> args) async {
    runs.add((exe, args));
    return 0;
  }

  bool shellOpen(String target) {
    shell.add(target);
    return true;
  }
}

void main() {
  final paths = [
    for (final n in hostileNames) '/home/anna/tmp/oblik-files/$n',
    for (final n in hostileNames)
      r'C:\Users\Анна Коваль\AppData\Local\Temp\' + n,
  ];

  test('Linux: xdg-open with the path as one argument, no shell', () async {
    for (final path in paths) {
      final calls = _Calls();
      final ok = await launchTarget(
        path,
        os: 'linux',
        run: calls.run,
        shellOpen: calls.shellOpen,
      );
      expect(ok, isTrue);
      expect(calls.runs.map((r) => r.$1), ['xdg-open']);
      expect(calls.runs.single.$2, [path]);
      expect(calls.shell, isEmpty);
    }
  });

  test('macOS: open with the path as one argument', () async {
    for (final path in paths) {
      final calls = _Calls();
      await launchTarget(
        path,
        os: 'macos',
        run: calls.run,
        shellOpen: calls.shellOpen,
      );
      expect(calls.runs.map((r) => r.$1), ['open']);
      expect(calls.runs.single.$2, [path]);
    }
  });

  test('Windows: ShellExecute with the path as it is, never cmd', () async {
    for (final path in paths) {
      final calls = _Calls();
      final ok = await launchTarget(
        path,
        os: 'windows',
        run: calls.run,
        shellOpen: calls.shellOpen,
      );
      expect(ok, isTrue);
      expect(calls.shell, [path]);
      expect(calls.runs, isEmpty);
    }
  });

  test('a program that does not start is false', () async {
    final ok = await launchTarget(
      '/x.pdf',
      os: 'linux',
      run: (_, _) async => throw const ProcessException('xdg-open', []),
      shellOpen: (_) => true,
    );
    expect(ok, isFalse);
  });

  test('an address of another scheme is not opened', () async {
    for (final url in [
      'javascript:alert(1)',
      'file:///etc/passwd',
      'ms-msdt:/id PCWDiagnostic',
      'calc.exe & echo',
    ]) {
      expect(await openExternalUrl(url), isFalse, reason: url);
    }
  });
}
