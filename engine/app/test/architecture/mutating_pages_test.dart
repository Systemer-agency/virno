// A page that writes what the user typed keeps the contract of a form: its
// write has a key, Ctrl+S (`AppCommands.save`) or, for a dialog or a command
// with parameters, Ctrl+Enter, and leaving it asks before the typed data is
// lost (`UnsavedGuard`; the forms of the builders register with
// `LeaveGuards.register`, a dialog of fields is a `FormDialog` or has its own
// `UnsavedGuard`; a bare `PopScope` is no guard). There are no per-file
// exceptions.
//
// The code shows what counts as «a page that writes typed data»: a library of
// `lib/features/` (a file with its `part`s) that holds a model of typed values
// (`FormModel`, `FormBuilder`, `DsFieldRows`) and calls a server write. A
// server write is a method of an API object (`ref.read(…ApiProvider)` or a name
// assigned from it) named `set…` / `save…` / `…Set` / `…Save`, or an RPC method
// `….set` / `….save` called by name.
//
// An irreversible action also asks first: an `AppAction(destructive: true)` has
// a `confirm:` question, or its `run` opens a question itself.
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

import 'source_scanner.dart';

/// A server write, recognized by its method name.
const _write = r'((?:set|save)[A-Z]\w*|[a-z]\w*(?:Set|Save)|set|save)';

final _rpcWrite = RegExp(
  r"""\(\s*'([a-z]\w*(?:\.\w+)*\.(?:set|save)[A-Za-z]*)'""",
);

final _model = RegExp(r'(?<![\w.])(FormModel|FormBuilder|DsFieldRows)\s*\(');

final _guard = RegExp(
  r'(?<![\w.])UnsavedGuard\s*\(|LeaveGuards\.register\s*\('
  r'|(?<![\w.])FormDialog\s*(<[^>]*>)?\(|showFormDialog\b',
);

/// The key that writes: the action's, or one of the page's bindings
/// (`CallbackShortcuts`: in a wizard, where Enter is on the button).
final _key = RegExp(
  r'shortcut:\s*AppCommands\.(save|submit)\b|LogicalKeyboardKey\.keyS\b'
  r'|AppCommands\.(save|submit)\s*:\s*'
  r'|DialogPrimary\.button\b|(?<![\w.])FormDialog\s*(<[^>]*>)?\(|showFormDialog\b',
);

/// The server writes that [code] (comments blanked, strings kept) calls.
Set<String> serverWrites(String code) {
  final receivers = {
    for (final m in RegExp(
      r'(?:final|var)\s+(\w+)\s*=\s*ref\s*\.\s*(?:read|watch)\(\s*\w+ApiProvider\s*\)',
    ).allMatches(code))
      m[1]!,
    for (final m in RegExp(
      r'\bget\s+(\w+)\s*=>\s*ref\s*\.\s*(?:read|watch)\(\s*\w+ApiProvider',
    ).allMatches(code))
      m[1]!,
  };
  return {
    for (final m in RegExp(
      r'ApiProvider\s*\)\s*\.\s*'
      '$_write'
      r'\s*\(',
    ).allMatches(code))
      m[1]!,
    for (final r in receivers)
      for (final m in RegExp(
        '(?<![\\w.])${RegExp.escape(r)}'
        r'\s*\.\s*'
        '$_write'
        r'\s*\(',
      ).allMatches(code))
        m[1]!,
    for (final m in _rpcWrite.allMatches(code))
      // Interface preferences save themselves; nothing is typed.
      if (m[1] != 'ui.prefs.set') m[1]!,
  };
}

/// What a library that writes typed data lacks: `guard`, `key`. Empty if it
/// keeps the contract (or writes nothing typed).
List<String> writePageGaps(String library) {
  final code = blankComments(library);
  final logic = blankCommentsAndStrings(library);
  if (serverWrites(code).isEmpty || !_model.hasMatch(logic)) return const [];
  return [
    if (!_guard.hasMatch(logic)) 'guard',
    if (!_key.hasMatch(logic)) 'key',
  ];
}

/// The destructive actions in [src] that ask nothing: no `confirm:`, and a
/// `run` that opens no question.
List<int> unaskedDestructive(String src) {
  final code = blankCommentsAndStrings(src);
  final out = <int>[];
  for (final (at, open) in callsOf(code, 'AppAction')) {
    final args = namedArgsAt(code, open);
    if (args['destructive']?.value.trim() != 'true') continue;
    if (args.containsKey('confirm')) continue;
    final run = args['run']?.value ?? '';
    // The handler named by `run: _x` or written in place.
    final name = RegExp(r'^\s*(?:\(\)\s*=>\s*)?(_?\w+)\s*(\(|$)')
        .firstMatch(run);
    var body = run;
    if (name != null) {
      final decl = RegExp(
        '(?:Future<[^>]*>|void|String\\?)\\s+${RegExp.escape(name[1]!)}\\s*\\(',
      ).firstMatch(code);
      if (decl != null) {
        final brace = code.indexOf(RegExp(r'[{=]'), decl.end);
        body += code.substring(
          brace,
          code[brace] == '{'
              ? closingOf(code, brace)
              : code.indexOf(';', brace),
        );
      }
    }
    if (!RegExp(r'show\w*Dialog|[cC]onfirm\w*\(|\bask:\s*true')
        .hasMatch(body)) {
      out.add(lineOf(src, at));
    }
  }
  return out;
}

/// The libraries of `lib/features/`: a file with the files of its `part`s
/// and the files of its folder it imports.
Iterable<(String, String)> featureLibraries() sync* {
  final sources = {
    for (final (path, src) in libSources())
      if (path.startsWith('lib/features/')) path: src,
  };
  for (final MapEntry(key: path, value: src) in sources.entries) {
    if (RegExp(r'^part of ', multiLine: true).hasMatch(src)) continue;
    final dir = File(path).parent.path;
    // Includes its parts and the files of its folder that it imports: a builder
    // page keeps its guard and its keys next to it (`catalog_item_leave`,
    // `catalog_item_actions`).
    final parts = [
      for (final m in RegExp(
        r"^(?:part|import) '([^/']+\.dart)';",
        multiLine: true,
      ).allMatches(src))
        sources['$dir/${m[1]}'] ?? '',
    ];
    yield (path, [src, ...parts].join('\n'));
  }
}

void main() {
  test('every page that writes typed data has its write key and asks before '
      'the data is lost', () {
    final gaps = [
      for (final (path, library) in featureLibraries())
        if (writePageGaps(library) case final g when g.isNotEmpty)
          '$path: ${g.join(', ')}',
    ];
    expect(gaps, isEmpty);
  });

  test('every irreversible action asks first', () {
    final unasked = [
      for (final (path, src) in libSources())
        for (final line in unaskedDestructive(src)) '$path:$line',
    ];
    expect(unasked, isEmpty);
  });

  group('the scanner', () {
    test(
      'a write through an API object is found; a setter of state is not',
      () {
        const src = '''
class _S {
  VatApi get _vat => ref.read(vatApiProvider);
  Future<void> a() async {
    final api = ref.read(settingsApiProvider);
    await api.policySet(org, v);
    await ref.read(productionApiProvider).setArticles(rows);
    await _vat.saveDataTable(org, codes);
    await ref.read(rpcProvider).call('rates.set', p);
    setState(() {});
    _model.set('x', 1);
    editor.setHeader('a', 1);
  }
}
''';
        expect(serverWrites(blankComments(src)), {
          'policySet',
          'setArticles',
          'saveDataTable',
          'rates.set',
        });
      },
    );

    test('a library with a model and a write lacks what it has not', () {
      const bare = '''
final m = FormModel(fields: f);
Future<void> s() => ref.read(xApiProvider).setThing(m.values);
''';
      expect(writePageGaps(bare), ['guard', 'key']);
      const kept = '''
final m = FormModel(fields: f);
Future<void> s() => ref.read(xApiProvider).setThing(m.values);
Widget b() => UnsavedGuard(child: ActionHost(actions: [
  AppAction(id: 'save', shortcut: AppCommands.save, run: s),
]));
''';
      expect(writePageGaps(kept), isEmpty);
      const noModel = '''
Future<void> s() => ref.read(xApiProvider).setThing(1);
''';
      expect(writePageGaps(noModel), isEmpty);
    });

    test('a destructive action without a question is found', () {
      const src = '''
List<AppAction> a() => [
  AppAction(id: 'a', label: 'A', destructive: true, run: _remove),
  AppAction(id: 'b', label: 'B', destructive: true, confirm: 'Точно?',
      run: _remove),
  AppAction(id: 'c', label: 'C', destructive: true, run: _ask),
];
Future<String?> _remove() async => null;
Future<String?> _ask() async {
  if (!await showConfirmDialog(context, title: 't')) return null;
  return null;
}
''';
      expect(unaskedDestructive(src), [2]);
    });
  });
}
