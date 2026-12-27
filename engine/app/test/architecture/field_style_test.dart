// Architecture guard of the design system:
// the look of fields is defined once, in lib/core/ui/ds/. A feature that
// gives a field its own padding, density, icon box, font size or border, or
// builds a dropdown / display field / in-field button by hand, fails here
// with the file, line and the shared component to use instead.
//
// The scanner reads Dart source with comments and string contents blanked
// out, finds the constructor calls below and looks only at the named
// arguments of that very call (balanced parentheses), so `contentPadding`
// of a ListTile or `style:` of a plain Text is never reported.
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

/// The design-system home: the only place allowed to style fields.
const _dsDir = 'lib/core/ui/ds/';

/// Files allowed to use a raw `InputDecorator` (not to style it): the
/// metadata editors keep their own decorator for focus and key handling of
/// reference fields; every style in it still comes from the design system.
const _decoratorAllowed = {'lib/core/ui/fields/field_editor/field_editor.dart'};

/// Named arguments of `InputDecoration(...)` that define the look. Allowed
/// only with a value taken from the design system (`Ds…`).
const _decorationStyleArgs = {
  'contentPadding',
  'isDense',
  'isCollapsed',
  'constraints',
  'prefixIconConstraints',
  'suffixIconConstraints',
  'labelStyle',
  'floatingLabelStyle',
  'hintStyle',
  'helperStyle',
  'errorStyle',
  'counterStyle',
  // The text under a field is never cut (DsFieldStyle.messageMaxLines).
  'helperMaxLines',
  'errorMaxLines',
  'hintMaxLines',
  'prefixStyle',
  'suffixStyle',
  'border',
  'enabledBorder',
  'focusedBorder',
  'errorBorder',
  'focusedErrorBorder',
  'disabledBorder',
  'fillColor',
  'visualDensity',
};

/// Arguments of `InputDecoration(...)` that hold icons.
const _iconArgs = {'prefixIcon', 'suffixIcon', 'prefix', 'suffix', 'icon'};

/// Named arguments of `TextField(...)` / `TextFormField(...)` that define
/// the look of the typed text.
const _textFieldStyleArgs = {'style', 'strutStyle'};

/// Constructors that must not appear outside the design system at all,
/// with the component to use instead.
const _forbiddenCalls = {
  'InputDecoration.collapsed': 'DsFieldStyle.gridCellDecoration',
  'InputDecorationTheme': 'DsFieldStyle.theme (AppTheme)',
  'InputDecorationThemeData': 'DsFieldStyle.theme (AppTheme)',
  'DropdownButtonFormField': 'DsDropdownField',
  'DropdownButton': 'DsDropdownField / DsInlineDropdown',
  'DropdownMenu': 'DsDropdownField',
};

final class Violation {
  Violation(this.file, this.line, this.message);

  final String file;
  final int line;
  final String message;

  @override
  String toString() => '$file:$line: $message';
}

/// Replaces comments and the contents of string literals by spaces, keeping
/// offsets (and so line numbers) intact.
String blankCommentsAndStrings(String src) {
  final out = StringBuffer();
  var i = 0;
  void blank(int end) {
    for (; i < end; i++) {
      out.write(src[i] == '\n' ? '\n' : ' ');
    }
  }

  while (i < src.length) {
    final c = src[i];
    final next = i + 1 < src.length ? src[i + 1] : '';
    if (c == '/' && next == '/') {
      final end = src.indexOf('\n', i);
      blank(end < 0 ? src.length : end);
    } else if (c == '/' && next == '*') {
      final end = src.indexOf('*/', i + 2);
      blank(end < 0 ? src.length : end + 2);
    } else if (c == "'" || c == '"') {
      final raw = i > 0 && src[i - 1] == 'r';
      final triple = src.startsWith(c * 3, i);
      final quote = triple ? c * 3 : c;
      out.write(quote);
      i += quote.length;
      var depth = 0;
      while (i < src.length) {
        if (!raw && src[i] == r'\') {
          blank(i + 2);
          continue;
        }
        if (!raw && src.startsWith(r'${', i)) {
          depth++;
          blank(i + 2);
          continue;
        }
        if (depth > 0 && src[i] == '}') {
          depth--;
          blank(i + 1);
          continue;
        }
        if (depth == 0 && src.startsWith(quote, i)) break;
        if (!triple && src[i] == '\n') break;
        blank(i + 1);
      }
      out.write(src.substring(i, (i + quote.length).clamp(0, src.length)));
      i += quote.length;
    } else {
      out.write(c);
      i++;
    }
  }
  return out.toString();
}

/// The text between the parenthesis at [open] and its match.
String _argsAt(String src, int open) {
  var depth = 0;
  for (var i = open; i < src.length; i++) {
    final c = src[i];
    if (c == '(' || c == '[' || c == '{') depth++;
    if (c == ')' || c == ']' || c == '}') {
      depth--;
      if (depth == 0) return src.substring(open + 1, i);
    }
  }
  return src.substring(open + 1);
}

/// Top-level named arguments of an argument list: name → value text.
Map<String, String> namedArgs(String args) {
  final parts = <String>[];
  var depth = 0;
  var start = 0;
  for (var i = 0; i < args.length; i++) {
    final c = args[i];
    if (c == '(' || c == '[' || c == '{') depth++;
    if (c == ')' || c == ']' || c == '}') depth--;
    if (c == ',' && depth == 0) {
      parts.add(args.substring(start, i));
      start = i + 1;
    }
  }
  parts.add(args.substring(start));
  final named = <String, String>{};
  final re = RegExp(r'^\s*([A-Za-z_]\w*)\s*:(?!:)([\s\S]*)$');
  for (final p in parts) {
    final m = re.firstMatch(p);
    if (m != null) named[m[1]!] = m[2]!.trim();
  }
  return named;
}

/// The arguments of a `labelled` call whose name is `null`.
final _nameless = RegExp(r'^\s*\w+\s*,\s*null\s*,');

/// A value taken from the design system: `DsX…`, `const DsX…`.
bool _fromDs(String value) => RegExp(r'^(const\s+)?Ds[A-Z]').hasMatch(value);

/// Calls of [name] (optionally with type arguments) in [src]: the offset of
/// the name and of its opening parenthesis.
Iterable<(int, int)> _calls(String src, String name) sync* {
  final re = RegExp(
    '(?<![\\w.])${RegExp.escape(name)}(?![\\w.])\\s*(<[^()]*?>)?\\s*\\(',
  );
  for (final m in re.allMatches(src)) {
    yield (m.start, m.end - 1);
  }
}

int _lineOf(String src, int offset) =>
    '\n'.allMatches(src.substring(0, offset)).length + 1;

/// All violations in one file's source; [path] is relative to `engine/app/`.
List<Violation> scan(String path, String source) {
  if (path.startsWith(_dsDir)) return const [];
  final src = blankCommentsAndStrings(source);
  final found = <Violation>[];
  void report(int offset, String message) =>
      found.add(Violation(path, _lineOf(src, offset), message));

  for (final MapEntry(key: call, value: instead) in _forbiddenCalls.entries) {
    for (final (at, _) in _calls(src, call)) {
      report(at, '$call outside the design system: use $instead');
    }
  }
  if (!_decoratorAllowed.contains(path)) {
    for (final (at, _) in _calls(src, 'InputDecorator')) {
      report(at, 'InputDecorator by hand: use DsValueField / DsReadOnlyField');
    }
  }
  // The argument lists of `DsFieldStyle.labelled(context, name, decoration)`,
  // which puts the name over the box, with their ends.
  final named = [
    for (final (_, open) in _calls(src, 'DsFieldStyle.labelled'))
      if (!_nameless.hasMatch(_argsAt(src, open)))
        (open, open + _argsAt(src, open).length),
  ];
  for (final (at, open) in _calls(src, 'InputDecoration')) {
    final args = namedArgs(_argsAt(src, open));
    final hasName = named.any((call) => at > call.$1 && at < call.$2);
    if (!hasName &&
        !args.containsKey('labelText') &&
        !args.containsKey('label')) {
      report(
        at,
        'InputDecoration without a label is lower than the other fields: use '
        'DsFieldStyle.bareDecoration',
      );
    }
    for (final MapEntry(key: name, value: value) in args.entries) {
      if (_decorationStyleArgs.contains(name) && !_fromDs(value)) {
        report(
          at,
          'InputDecoration($name: …): field styling belongs to '
          'DsFieldStyle',
        );
      }
      // Icons in a field come sized and boxed from the design system.
      if (_iconArgs.contains(name) &&
          RegExp(r'\b(Icon|IconButton|InkWell|GestureDetector)\s*\(')
              .hasMatch(value)) {
        report(
          at,
          'hand-made icon in $name: use DsFieldButton, '
          'DsSearchField or DsValueField(actions:)',
        );
      }
    }
  }
  for (final call in ['TextField', 'TextFormField']) {
    for (final (at, open) in _calls(src, call)) {
      final args = namedArgs(_argsAt(src, open));
      for (final MapEntry(key: name, value: value) in args.entries) {
        if (_textFieldStyleArgs.contains(name) && !_fromDs(value)) {
          report(
            at,
            '$call($name: …): the field text is DsFieldStyle.text '
            '(theme bodyLarge)',
          );
        }
      }
    }
  }
  return found;
}

void main() {
  group('scanner', () {
    // The scanner itself: what it must and must not report.
    List<String> messages(String code) => [
      for (final v in scan('lib/features/x.dart', code)) v.message,
    ];

    test('reports field styling on decorations', () {
      expect(
        messages('final d = InputDecoration(labelText: "a", isDense: true);'),
        [contains('isDense')],
      );
      expect(
        messages('''
          TextField(decoration: const InputDecoration(
            labelText: 'Код',
            contentPadding: EdgeInsets.zero,
            suffixIcon: IconButton(icon: Icon(DsIcons.close), onPressed: f),
          ));'''),
        [contains('contentPadding'), contains('suffixIcon')],
      );
      expect(
        messages(
          'InputDecoration(labelText: "a", '
          'prefixIcon: Icon(DsIcons.search, size: 18));',
        ),
        [contains('prefixIcon')],
      );
      expect(messages('InputDecoration(hintText: "a");'), [
        contains('bareDecoration'),
      ]);
      expect(
        messages(
          'DsFieldStyle.labelled(context, name, InputDecoration(errorText: e));',
        ),
        isEmpty,
      );
      expect(
        messages(
          'DsFieldStyle.labelled(context, null, InputDecoration(errorText: e));',
        ),
        [contains('bareDecoration')],
      );
      expect(messages('TextField(style: TextStyle(fontSize: 16));'), [
        contains('style'),
      ]);
      expect(messages('DropdownButtonFormField<String>(items: const []);'), [
        contains('DsDropdownField'),
      ]);
      expect(
        messages('Widget b() => InputDecorator(decoration: d, child: c);'),
        [contains('DsValueField')],
      );
    });

    test('ignores other widgets, comments, strings and Ds values', () {
      expect(
        messages('''
          // InputDecoration(isDense: true) in a comment
          final s = 'InputDecoration(contentPadding: x)';
          ListTile(contentPadding: EdgeInsets.zero, title: Text('a'));
          Text('a', style: TextStyle(fontSize: 12));
          InputDecoration(
            labelText: 'Курс \${x.map((y) => y).join()}',
            helperStyle: DsFieldStyle.helperOf(context, warning: true),
            errorText: e,
            filled: readOnly,
            suffixIcon: DsFieldButton(icon: DsIcons.close, tooltip: 't',
              onPressed: () => f(a: 1)),
          );
          TextField(style: DsFieldStyle.codeText);
          final d = MyDropdownButtonX(isDense: true);'''),
        isEmpty,
      );
    });
  });

  test('no field styling outside lib/core/ui/ds/', () {
    final lib = Directory('lib');
    final violations = <Violation>[];
    for (final f in lib.listSync(recursive: true).whereType<File>()) {
      if (!f.path.endsWith('.dart')) continue;
      final path = f.path.replaceAll(r'\', '/');
      violations.addAll(scan(path, f.readAsStringSync()));
    }
    if (violations.isNotEmpty) {
      fail(
        'Fields get their look from lib/core/ui/ds/:\n'
        '${violations.join('\n')}',
      );
    }
  });
}
