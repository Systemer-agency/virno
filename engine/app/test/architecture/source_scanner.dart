// Helpers for the architecture guards that read Dart source without a parser.
//
// Comments and the contents of string literals are blanked out (offsets and
// line numbers stay), so a call named in a comment or a message is never
// reported. Calls are found by name and their argument lists by balanced
// brackets, so a rule looks only at the named arguments of that very call.
import 'dart:io';

final class Violation {
  Violation(this.file, this.line, this.message);

  final String file;
  final int line;
  final String message;

  @override
  String toString() => '$file:$line: $message';
}

/// Replaces comments and the contents of string literals with spaces, keeping
/// offsets (and so line numbers) intact. Quotes stay; interpolations `${…}` are
/// blanked with the string.
String blankCommentsAndStrings(String src) => _blank(src, strings: true);

/// Replaces only the comments with spaces, keeping offsets (and so line
/// numbers) intact; the string literals stay as written, for the rules that
/// look at strings (a method name, a type code). A `//` inside a string is not
/// a comment.
String blankComments(String src) => _blank(src, strings: false);

String _blank(String src, {required bool strings}) {
  final out = StringBuffer();
  var i = 0;
  void blank(int end) {
    for (; i < end; i++) {
      out.write(src[i] == '\n' ? '\n' : ' ');
    }
  }

  // Blanks or keeps the contents of a string.
  void inString(int end) {
    if (strings) {
      blank(end);
    } else {
      out.write(src.substring(i, end));
      i = end;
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
          inString((i + 2).clamp(0, src.length));
          continue;
        }
        if (!raw && src.startsWith(r'${', i)) {
          depth++;
          inString(i + 2);
          continue;
        }
        if (depth > 0 && src[i] == '}') {
          depth--;
          inString(i + 1);
          continue;
        }
        if (depth == 0 && src.startsWith(quote, i)) break;
        // A line break ends a one-line string, not an interpolation of it.
        if (!triple && depth == 0 && src[i] == '\n') break;
        inString(i + 1);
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

/// A string literal of the source: where its contents start and the
/// contents as written (escapes and interpolations included).
typedef StringLiteral = ({int start, String value});

/// The string literals of [src], outside comments. Adjacent literals
/// (`'a' 'b'`) are two; an interpolation is part of its literal.
Iterable<StringLiteral> stringLiterals(String src) sync* {
  // In the blanked text only the delimiters of the literals are quotes.
  final delimiters = blankCommentsAndStrings(src);
  final kept = blankComments(src);
  var i = 0;
  while (i < delimiters.length) {
    final c = delimiters[i];
    if (c != "'" && c != '"') {
      i++;
      continue;
    }
    final quote = delimiters.startsWith(c * 3, i) ? c * 3 : c;
    final open = i + quote.length;
    final found = delimiters.indexOf(quote, open);
    final close = found < 0 ? delimiters.length : found;
    yield (start: open, value: kept.substring(open, close));
    i = close + quote.length;
  }
}

/// The offset of the bracket that closes the one at [open]; the length of [src]
/// if there is none.
int closingOf(String src, int open) {
  var depth = 0;
  for (var i = open; i < src.length; i++) {
    final c = src[i];
    if (c == '(' || c == '[' || c == '{') depth++;
    if (c == ')' || c == ']' || c == '}') {
      depth--;
      if (depth == 0) return i;
    }
  }
  return src.length;
}

/// A named argument of a call: its value text and where the value is in the
/// source (so the original, unblanked text can be read back).
typedef NamedArg = ({String value, int start, int end});

/// Top-level named arguments of the call whose `(` is at [open]:
/// name → value. Offsets are absolute in [src].
Map<String, NamedArg> namedArgsAt(String src, int open) {
  final close = closingOf(src, open);
  final named = <String, NamedArg>{};
  var depth = 0;
  var start = open + 1;
  final re = RegExp(r'^\s*([A-Za-z_]\w*)\s*:(?!:)');
  void part(int end) {
    final text = src.substring(start, end);
    final m = re.firstMatch(text);
    if (m == null) return;
    final valueStart = start + m.end;
    final value = src.substring(valueStart, end);
    final lead = value.length - value.trimLeft().length;
    named[m[1]!] = (
      value: value.trim(),
      start: valueStart + lead,
      end: valueStart + value.trimRight().length,
    );
  }

  for (var i = open + 1; i < close; i++) {
    final c = src[i];
    if (c == '(' || c == '[' || c == '{') depth++;
    if (c == ')' || c == ']' || c == '}') depth--;
    if (c == ',' && depth == 0) {
      part(i);
      start = i + 1;
    }
  }
  part(close);
  return named;
}

/// The value of the named argument whose name ends at [colon] (the `:`),
/// up to the next top-level `,` or the closing bracket.
String valueAfter(String src, int colon) {
  var depth = 0;
  for (var i = colon + 1; i < src.length; i++) {
    final c = src[i];
    if (c == '(' || c == '[' || c == '{') depth++;
    if (c == ')' || c == ']' || c == '}') {
      if (depth == 0) return src.substring(colon + 1, i).trim();
      depth--;
    }
    if (c == ',' && depth == 0) return src.substring(colon + 1, i).trim();
  }
  return src.substring(colon + 1).trim();
}

/// A value taken from the design system: `DsX…`, `const DsX…`.
bool fromDs(String value) => RegExp(r'^(const\s+)?Ds[A-Z]').hasMatch(value);

/// Calls of [name] (optionally with type arguments) in [src]: the offset of
/// the name and of its opening parenthesis. `Foo` does not match `Foo.bar(`
/// nor `MyFoo(`.
Iterable<(int, int)> callsOf(String src, String name) sync* {
  final re = RegExp(
    '(?<![\\w.])${RegExp.escape(name)}(?![\\w.])\\s*(<[^()]*?>)?\\s*\\(',
  );
  for (final m in re.allMatches(src)) {
    yield (m.start, m.end - 1);
  }
}

int lineOf(String src, int offset) =>
    '\n'.allMatches(src.substring(0, offset)).length + 1;

/// Every Dart file under `lib/` as (path relative to `engine/app/`, source).
Iterable<(String, String)> libSources() sync* {
  for (final f in Directory(
    'lib',
  ).listSync(recursive: true).whereType<File>()) {
    if (!f.path.endsWith('.dart')) continue;
    yield (f.path.replaceAll(r'\', '/'), f.readAsStringSync());
  }
}
