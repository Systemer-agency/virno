// The rules of the boundary between the program's client (the package of
// engine/app/) and the clients of other editions and the packages of modules
// outside it. They cover what a file says about another package (its folder,
// its package, the `source` names of a module outside the client, the code of
// its module (`token`), a text of its module in `lib/` (`text`)) and the texts
// about MCP, the agent channel of the Enterprise edition.
//
// The rules belong to the program, while the markers of the editions that the
// program does not know live with those editions (their release looks for them
// in a build). The program's test (edition_boundary_test.dart) applies the
// rules with what the program itself knows (the folders, the package of the
// Enterprise edition, the sample module), and the repository applies them with
// every marker of the release.
import 'dart:io';

import 'source_scanner.dart';

/// `kind value` lines of a file of markers (`token`, `text`, `source`).
Map<String, List<String>> readMarkers(String text, {String file = 'markers'}) {
  final out = <String, List<String>>{'token': [], 'text': [], 'source': []};
  for (final raw in text.split('\n')) {
    final line = raw.trim();
    if (line.isEmpty || line.startsWith('#')) continue;
    final at = line.indexOf(' ');
    final kind = at < 0 ? line : line.substring(0, at);
    final value = at < 0 ? '' : line.substring(at + 1).trim();
    if (!out.containsKey(kind) || value.isEmpty) {
      throw FormatException('$file: «$line»');
    }
    out[kind]!.add(value);
  }
  return out;
}

/// The names of the sample module outside engine/app/ (modules/sample/client),
/// an open example, not another edition: the client never names it, though a
/// build may carry it. Its folder is named without `ce/`, the way its relative
/// imports reach it (`../../modules/sample/client/…`); the release build looks
/// for the same names.
const sampleSources = [
  'oblik_sample',
  'modules/sample/client',
  'sampleModule',
  'sample_module',
  'sampleEditionModules',
];

/// What the program itself knows to look for: only the sources of the sample
/// module, with no text and no code of a module of another edition.
Map<String, List<String>> openMarkers() => {
  'token': <String>[],
  'text': <String>[],
  'source': [...sampleSources],
};

/// The package folders of the other editions, with a slash: that of the
/// assistant, which is the same text that the `edition` check of engine/xtask
/// looks for in ce/ (no document there contains it), and that of the Enterprise
/// edition as a segment of a path (at the start, or after a slash (`../`), a
/// quote, a bracket or a space), so `free/` or `tree/` is not it. engine/app/
/// has no exception at all.
final _folder = RegExp(
  '${RegExp.escape('assistant/')}'
  r'''|(?:^|(?<=[/'"`(\s]))ee/''',
  multiLine: true,
);

/// The package names of the other editions that no marker of the release
/// carries: the client of the Enterprise edition.
const _packages = ['oblik_enterprise'];

/// What [path] (relative to the scanned root) with [text] says about the other
/// edition: its folder, a `source` marker and a `token` (the code of its
/// module, a word only the module has, matched where no ASCII letter, digit or
/// `_` is next to it) anywhere, and a `text` marker in a Dart file of `lib/`.
List<String> violations(
  String path,
  String text,
  Map<String, List<String>> markers,
) {
  final out = <String>[];
  for (final m in _folder.allMatches(text)) {
    out.add('$path:${lineOf(text, m.start)}: the folder of the other edition');
  }
  for (final s in [...markers['source']!, ..._packages]) {
    for (var i = text.indexOf(s); i >= 0; i = text.indexOf(s, i + 1)) {
      out.add('$path:${lineOf(text, i)}: «$s»');
    }
  }
  if (path.startsWith('lib/') && path.endsWith('.dart')) {
    for (final t in markers['text']!) {
      for (var i = text.indexOf(t); i >= 0; i = text.indexOf(t, i + 1)) {
        out.add('$path:${lineOf(text, i)}: the text «$t» of the module');
      }
    }
  }
  for (final t in markers['token']!) {
    final word = RegExp('(?<![A-Za-z0-9_])${RegExp.escape(t)}(?![A-Za-z0-9_])');
    for (final m in word.allMatches(text)) {
      out.add(
        '$path:${lineOf(text, m.start)}: the code «$t» of the module of the '
        'other edition',
      );
    }
  }
  return out;
}

/// MCP, the agent channel of the Enterprise edition, as a word: `mcp`, `MCP` or
/// `Mcp` with no Latin letter before it and no lowercase one after it (`/mcp`,
/// `ledgerd mcp`, `MCP-адаптер`, `agent-connect-copy-mcp`, `mcpServers`), but
/// not a word that merely has the letters inside.
final _mcpWord = RegExp('(?<![A-Za-z])(?:mcp|MCP|Mcp)(?![a-z])');

/// The string literals that name MCP in the Dart file [path] with [text]. The
/// open program neither describes MCP nor offers its settings: the MCP part of
/// the token dialogs comes from the client of the Enterprise edition through
/// the slot `agentChannel` (`features/users/users_slots.dart`). Comments are
/// not searched; a generated `*.g.dart` mirrors the description of the API,
/// which the test of the server keeps without MCP in the open edition.
List<String> mcpTexts(String path, String text) => [
  if (path.endsWith('.dart') && !path.endsWith('.g.dart'))
    for (final l in stringLiterals(text))
      if (_mcpWord.hasMatch(l.value))
        '$path:${lineOf(text, l.start)}: «${l.value}»',
];

/// The files of the client that name what the rules look for on purpose:
/// the rules and their tests hold the samples they refuse.
const ruleFiles = {
  'test/architecture/edition_rules.dart',
  'test/architecture/edition_boundary_test.dart',
};

/// Folders that are no source: builds, caches, generated, packages of Node.
const _skipped = {
  'build',
  '.dart_tool',
  'node_modules',
  'ephemeral',
  '.idea',
  '.git',
};

/// Every text file under [root] as (path relative to [root], text); files that
/// are not UTF-8 (a font, an image) are not text and are left out.
List<(String, String)> textFiles(String root) {
  final out = <(String, String)>[];
  void walk(Directory dir) {
    for (final e in dir.listSync()..sort((a, b) => a.path.compareTo(b.path))) {
      final name = e.uri.pathSegments.where((s) => s.isNotEmpty).last;
      if (e is Directory) {
        if (!_skipped.contains(name)) walk(e);
      } else if (e is File) {
        final String text;
        try {
          text = e.readAsStringSync();
        } on FileSystemException {
          continue;
        }
        final rel = e.path
            .replaceAll(r'\', '/')
            .substring(root.length)
            .replaceFirst(RegExp('^/'), '');
        out.add((rel, text));
      }
    }
  }

  walk(Directory(root));
  return out;
}
