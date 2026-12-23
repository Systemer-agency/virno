// Architecture guard of the schema-driven UI: the features do not grow back the
// patterns that the core replaced: their own keys of a list, their own loading
// and busy flags, a listener of changes in a widget, raw text fields, and a
// branch on a type code in the generic forms or anywhere in the core of the
// client (`lib/core/`: the registries of extensions live in the features).
//
// The rule ACCESS is strict over all of `lib/` (no list): the client names no
// permission code and reads no access of a method. The server decides what to
// hide and what to disable (the menu, `availableActions` with the reason,
// `refAccess`, `fieldStates`, 1007 with its text).
//
// Every rule holds in every file of the features with no list of exceptions (no
// ratchets): a screen that needs what a rule forbids gets a building block of
// the core instead.

import 'package:flutter_test/flutter_test.dart';

import 'source_scanner.dart';

/// A rule: its name in the lists, what replaces the pattern, the patterns
/// (on the code without comments and strings) and where it applies.
typedef BuilderRule = ({
  String name,
  String instead,
  List<RegExp> patterns,
  List<String> only,
});

final builderRules = <BuilderRule>[
  (
    name: 'KEYS',
    instead: 'AppAction(shortcut: AppCommands.…) in an ActionHost',
    patterns: [RegExp(r'LogicalKeyboardKey\.(insert|f2|f9|delete)\b')],
    only: const [],
  ),
  (
    name: 'STATE',
    instead: 'a FutureProvider + AsyncView',
    patterns: [
      RegExp(r'\b_loading\b'),
      RegExp(r'\b_error\s*='),
      RegExp(r'\b_seq\b'),
    ],
    only: const [],
  ),
  (
    name: 'LISTEN',
    instead: 'reloadOnChanges(ref, …) in the provider',
    patterns: [RegExp(r'listen\(\s*changesProvider')],
    only: const [],
  ),
  (
    name: 'BUSY',
    instead: 'runAction / ActionHost',
    patterns: [RegExp(r'\b_busy\b'), RegExp(r'\b_saving\b')],
    only: const [],
  ),
  (
    name: 'RAWFIELD',
    instead: 'FormBuilder / showFormDialog (FieldMeta)',
    patterns: [RegExp(r'\b(TextField|TextFormField)\(')],
    only: const [],
  ),
  // Waiting for a form opened from a page is forbidden: `await context.push`
  // never completes when the form is left by `go` (the menu, Ctrl+K, an
  // address), and the action that opened it stays busy.
  (
    name: 'PUSHWAIT',
    instead: 'pushPage(context, location)',
    patterns: [RegExp(r'await\s+context\s*\.\s*push\b')],
    only: const [],
  ),
  (
    name: 'TYPECODE',
    instead: 'an addition of the module to documentForm / catalogCard',
    patterns: [
      RegExp(r'meta\.code\s*=='),
      RegExp(r'doc\.type\s*=='),
      RegExp(r'switch\s*\(\s*meta\.code\s*\)'),
    ],
    only: const [
      'features/documents/document_form_page/',
      'features/catalogs/catalog_item_page/',
      'core/',
    ],
  ),
];

/// One violation: a rule broken in a file (path from `engine/app/lib/`), at the
/// first line where it is.
typedef BuilderHit = ({String rule, String path, int line});

/// ACCESS: a string of a permission code (`document:{id}:POST`,
/// `report:trial_balance:RUN`, `special:period_lock`), or a key of the access
/// of a method or of a rejection (`x-access`, `NO_PERMISSION`, `grantedBy`,
/// `permission`), looked for in the string literals.
final accessStrings = <RegExp>[
  RegExp(
    r':(READ|CHOOSE|CREATE|EDIT|POST|UNPOST|MARK_DELETION|PRINT|RUN|VIEW|'
    r'EXPORT|SET_STATUS)\b',
  ),
  RegExp(r'^special:'),
  RegExp(
    r'^(x-access|x-permission|x-agent|NO_PERMISSION|grantedBy|permission)$',
  ),
];

/// ACCESS in the code: a read of a permission (`meta.permission`).
final accessCode = RegExp(r'\.permission\b');

/// What may name permissions as data: the API reference (a method's `x-access`
/// on its page, for the reader) and the screens of roles and of user
/// permissions (`features/users/`, which edit and show the permissions
/// themselves, `access.*`). Neither branches on a permission.
const accessExempt = [
  'features/api_docs/',
  'core/models/api_docs.dart',
  'features/users/',
];

/// The ACCESS hit in [source] of [path] (from `engine/app/lib/`), reported at
/// its first line; `null` if there is none.
BuilderHit? scanAccess(String path, String source) {
  if (accessExempt.any(path.startsWith)) return null;
  int? first;
  for (final lit in stringLiterals(source)) {
    if (accessStrings.any((re) => re.hasMatch(lit.value))) {
      first = lit.start;
      break;
    }
  }
  final code = accessCode.firstMatch(blankCommentsAndStrings(source));
  if (code != null && (first == null || code.start < first)) {
    first = code.start;
  }
  return first == null
      ? null
      : (rule: 'ACCESS', path: path, line: lineOf(source, first));
}

/// The rules [source] of [path] (from `engine/app/lib/`) breaks, one hit per
/// rule, at its first line.
List<BuilderHit> scanBuilders(String path, String source) {
  final src = blankCommentsAndStrings(source);
  final hits = <BuilderHit>[];
  for (final rule in builderRules) {
    if (rule.only.isNotEmpty && !rule.only.any(path.startsWith)) continue;
    int? first;
    for (final re in rule.patterns) {
      final m = re.firstMatch(src);
      if (m != null && (first == null || m.start < first)) first = m.start;
    }
    if (first != null) {
      hits.add((rule: rule.name, path: path, line: lineOf(src, first)));
    }
  }
  return hits;
}

void main() {
  group('the scanner', () {
    List<String> rules(String code, {String path = 'features/x/x.dart'}) => [
      for (final h in scanBuilders(path, code)) h.rule,
    ];

    test('finds each pattern', () {
      expect(rules('if (e.logicalKey == LogicalKeyboardKey.insert) {}'), [
        'KEYS',
      ]);
      expect(rules('case LogicalKeyboardKey.f9:'), ['KEYS']);
      expect(rules('case LogicalKeyboardKey.delete:'), ['KEYS']);
      expect(rules('bool _loading = false;'), ['STATE']);
      expect(rules('setState(() => _error = e);'), ['STATE']);
      expect(rules('final seq = ++_seq;'), ['STATE']);
      expect(rules('ref.listen(changesProvider, (_, n) {});'), ['LISTEN']);
      expect(
        rules('ref\n  ..watch(x)\n  ..listen(\n    changesProvider, f);'),
        ['LISTEN'],
      );
      expect(rules('await context.push(AppRoutes.document(id));'), [
        'PUSHWAIT',
      ]);
      expect(rules('context.push<Object?>(location).ignore();'), isEmpty);
      expect(rules('if (_busy) return;'), ['BUSY']);
      expect(rules('setState(() => _saving = true);'), ['BUSY']);
      expect(rules('const TextField(decoration: d);'), ['RAWFIELD']);
      expect(rules('TextFormField(controller: c)'), ['RAWFIELD']);
      const form = 'features/documents/document_form_page/x.dart';
      const card = 'features/catalogs/catalog_item_page/y.dart';
      expect(rules("if (meta.code == 'x') {}", path: form), ['TYPECODE']);
      expect(rules("if (doc.type == 'x') {}", path: form), ['TYPECODE']);
      expect(rules('switch ( meta.code ) {}', path: card), ['TYPECODE']);
      expect(rules("if (meta.code == 'x') {}", path: 'core/ui/x/x.dart'), [
        'TYPECODE',
      ]);
      expect(rules('bool _busy = false;', path: 'core/ui/x/x.dart'), ['BUSY']);
    });

    test('reports one line per rule and file, at the first hit', () {
      final hits = scanBuilders(
        'features/x/x.dart',
        'bool _busy = false;\n'
            'bool _loading = true;\n'
            'void f() { _busy = true; _seq++; }\n',
      );
      expect(
        [for (final h in hits) '${h.rule}:${h.line}'],
        ['STATE:2', 'BUSY:1'],
      );
    });

    test('skips comments, strings, look-alikes and other places', () {
      expect(
        rules('''
          // LogicalKeyboardKey.delete, _busy, TextField( in a comment
          /* ref.listen(changesProvider, f) */
          final s = 'LogicalKeyboardKey.insert _loading TextField(';
          final k = LogicalKeyboardKey.f10;
          final i = LogicalKeyboardKey.insertX;
          final busyId = _busyId;
          var _loadingMore = false;
          if (_error != null) {}
          final f = DsTextField(label: s);
          final h = TextFieldHarness;
          ref.listen(otherProvider, f);
          final t = meta.code == 'x';
          if (item.code == 'x' || meta.code != 'y') {}'''),
        isEmpty,
      );
      expect(
        rules(
          "if (item.code == 'x' || meta.code != 'y' || doc.kind == 'z') {}",
          path: 'features/documents/document_form_page/x.dart',
        ),
        isEmpty,
      );
    });

    test('ACCESS finds the codes of rights and skips the rest', () {
      String? hit(String code, {String path = 'core/ui/x/x.dart'}) =>
          scanAccess(path, code)?.rule;
      expect(hit("const p = 'document:{doc}:POST';"), 'ACCESS');
      expect(hit("final r = 'report:trial_balance:RUN';"), 'ACCESS');
      expect(hit("if (c == 'special:period_lock') {}"), 'ACCESS');
      expect(hit("final a = m['x-access'];"), 'ACCESS');
      expect(hit("if (data['reason'] == 'NO_PERMISSION') {}"), 'ACCESS');
      expect(hit("final g = data['grantedBy'];"), 'ACCESS');
      expect(hit('if (meta.permission != null) {}'), 'ACCESS');
      expect(
        hit("final a = m['x-access'];", path: 'features/api_docs/x/x.dart'),
        isNull,
      );
      expect(
        hit(
          "final c = 'catalog:counterparty:READ';",
          path: 'features/users/x.dart',
        ),
        isNull,
      );
      expect(
        hit('''
          // document:{doc}:POST in a comment, meta.permission too
          final presence = 'document:\$id';
          final id = 'item:catalog:\$code';
          final p = 'Немає права «Проведення»';
          final key = 'action:create';
          final k = LogicalKeyboardKey.f2;'''),
        isNull,
      );
    });
  });

  test('features use the builders of the core; the core compares no type '
      'codes; the client names no right', () {
    final features = <BuilderHit>[];
    final inCore = <BuilderHit>[];
    final access = <BuilderHit>[];
    for (final (file, source) in libSources()) {
      final path = file.substring('lib/'.length);
      if (scanAccess(path, source) case final h?) access.add(h);
      if (file.startsWith('lib/core/')) {
        inCore.addAll(
          scanBuilders(path, source).where((h) => h.rule == 'TYPECODE'),
        );
      } else if (file.startsWith('lib/features/')) {
        features.addAll(scanBuilders(path, source));
      }
    }
    final problems = <String>[
      for (final hit in access)
        'lib/${hit.path}:${hit.line}: ACCESS — the client names no code of '
            'a right: hide by the menu of the server (MenuAccess), disable '
            'by availableActions / refAccess / fieldStates with their reason',
      for (final hit in inCore)
        'lib/${hit.path}:${hit.line}: TYPECODE — the core of the client does '
            'not compare type codes; move the branch to an addition of the '
            'module to the slots documentForm / catalogCard',
      for (final hit in features)
        'lib/${hit.path}:${hit.line}: ${hit.rule} — use '
            '${builderRules.firstWhere((r) => r.name == hit.rule).instead}',
    ];
    expect(problems, isEmpty, reason: problems.join('\n'));
  });
}
