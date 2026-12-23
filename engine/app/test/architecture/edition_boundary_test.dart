// The program's client does not know the client of another edition («У пакунку
// клієнта community немає панелі чату»). The client of another edition is a
// package outside engine/app/ that imports engine/app/, never the other way
// round: no file of engine/app/ imports it or names its folder or its package.
// The client of the Enterprise edition (the report builder) is the package
// `oblik_enterprise` in the folder of that edition: engine/app/ names neither.
//
// The same holds for the package of a module outside engine/app/
// (modules/<code>/client): the sample module `sample` is an open example, not
// another edition, so engine/app/ never names it, though a build may carry it.
//
// The rules are in edition_rules.dart. Here they run with what the program
// itself knows (the folders, the package of the Enterprise edition, the sample
// module). The markers of the editions that the program does not know (the
// codes of their modules, their texts) live with those editions, which apply
// the same rules to this package with every marker their release looks for.
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

import 'edition_rules.dart';

void main() {
  final markers = openMarkers();

  test(
    'no file of ce/engine/app/ imports or names the client of another edition',
    () {
      final files = textFiles('.');
      // The walk is real: the sources, the tests, the web folder.
      expect(files.length, greaterThan(1000));
      for (final f in [
        'lib/main.dart',
        'lib/bootstrap.dart',
        'web/index.html',
      ]) {
        expect(files.any((x) => x.$1 == f), isTrue, reason: f);
      }
      final found = [
        // The rules and this file name what they look for, and hold the samples
        // they refuse.
        for (final (path, text) in files.where(
          (f) => !ruleFiles.contains(f.$1),
        ))
          ...violations(path, text, markers),
      ];
      expect(
        found,
        isEmpty,
        reason:
            'ce/engine/app/ knows the client of another edition (packages.md §7): it '
            'lives in its own package and imports ce/engine/app/, never the other way\n'
            '${found.join('\n')}',
      );
    },
  );

  test('the rule finds an import, a name and the code of the module', () {
    const lib = 'lib/core/x.dart';
    // The code and the text of a module of another edition, as its markers name
    // them.
    final withModule = {
      'token': ['other_module'],
      'text': ['Текст іншого модуля'],
      'source': ['oblik_other', ...sampleSources],
    };
    for (final (path, text) in [
      (lib, "import '../../../../../assistant/client/lib/main.dart';\n"),
      (lib, "import 'package:oblik_other/main.dart';\n"),
      ('test/x_test.dart', "export '../../assistant/x.dart';\n"),
      ('pubspec.yaml', 'dependencies:\n  x:\n    path: ../assistant/x\n'),
      (lib, "const m = ClientModule('other_module', label: 'x');\n"),
      (lib, "const s = 'module: other_module';\n"),
      ('test/x_test.dart', "f('other_module');\n"),
      (lib, "const t = 'Текст іншого модуля';\n"),
    ]) {
      expect(violations(path, text, withModule), isNotEmpty, reason: text);
    }
    for (final (path, text) in [
      (lib, '// як «Помічник» у BAS: крок за кроком\n'),
      (lib, "const k = 'LaunchAssistant';\n"),
      (lib, "const r = 'assistant';\n"),
      (lib, '// docs/assistant-plan/README.md §5\n'),
      (lib, "const w = 'my_other_module_x';\n"),
      // A text of a module is looked for only in lib/.
      ('test/x_test.dart', "const t = 'Текст іншого модуля';\n"),
    ]) {
      expect(violations(path, text, withModule), isEmpty, reason: text);
    }
  });

  // This is the positive control for the package of a module outside
  // engine/app/: the rule finds its package, its folder and its module there,
  // so engine/app/ is searched for names that the package really has.
  test('the markers name the package of the sample module', () {
    const root = '../../modules/sample/client';
    expect(Directory(root).existsSync(), isTrue, reason: root);
    final found = [
      for (final (path, text) in textFiles(root))
        ...violations(path, text, markers),
    ];
    for (final s in sampleSources) {
      expect(found.any((v) => v.contains('«$s»')), isTrue, reason: s);
    }
  });

  test('the rule finds the package of the Enterprise edition and its folder, '
      'not a word that ends in «ee/»', () {
    const lib = 'lib/core/x.dart';
    for (final text in [
      "import 'package:oblik_enterprise/main.dart';\n",
      "import '../../../../../ee/client/lib/main.dart';\n",
      'ee/client/lib/main.dart\n',
      '// built with `flutter build web -t ../../../ee/client/lib/main.dart`\n',
      '// the package in ee/client\n',
      'dependencies:\n  x:\n    path: "../../../ee/client"\n',
    ]) {
      expect(violations(lib, text, markers), isNotEmpty, reason: text);
    }
    for (final text in [
      "const p = 'free/x';\n",
      '// a tree/ of folders, a fee/ of a bank\n',
      "const u = 'https://example.com/coffee/';\n",
    ]) {
      expect(violations(lib, text, markers), isEmpty, reason: text);
    }
  });

  test('no text of ce/engine/app/lib names MCP, the channel of the Enterprise '
      'edition', () {
    final files = textFiles('lib');
    expect(files.length, greaterThan(500));
    final found = [
      for (final (path, text) in files) ...mcpTexts('lib/$path', text),
    ];
    expect(
      found,
      isEmpty,
      reason:
          'the open program has no MCP: its texts in the dialogs of a token '
          'belong to the part of the Enterprise edition (the slot '
          '`agentChannel`)\n${found.join('\n')}',
    );
  });

  test('the rule finds MCP in a text, not in a comment or another word', () {
    const lib = 'lib/features/x.dart';
    for (final text in [
      "const t = 'Скопіювати налаштування MCP';\n",
      "const k = Key('agent-connect-copy-mcp');\n",
      "const u = 'http://127.0.0.1:17380/mcp';\n",
      "const c = 'запустіть ledgerd mcp';\n",
      "const m = {'mcpServers': {}};\n",
      "const a = 'MCP-адаптер';\n",
      "const s = 'Mcp';\n",
    ]) {
      expect(mcpTexts(lib, text), isNotEmpty, reason: text);
    }
    for (final (path, text) in [
      (lib, '// the settings of MCP, a comment\n'),
      (lib, '/// `ledgerd mcp`\n'),
      (lib, "const w = 'somemcpword';\n"),
      ('lib/core/models/server_enums.g.dart', "  mcp('MCP'),\n"),
    ]) {
      expect(mcpTexts(path, text), isEmpty, reason: text);
    }
  });

  test('the rule finds an import of the package of the sample module', () {
    const lib = 'lib/core/x.dart';
    for (final text in [
      "import 'package:oblik_sample/main.dart';\n",
      "import '../../../../modules/sample/client/lib/main.dart';\n",
      '// the modules: [...openClientModules, sampleModule]\n',
    ]) {
      expect(violations(lib, text, markers), isNotEmpty, reason: text);
    }
  });
}
