// The scanner of the async-gap guard (mounted_after_await_test.dart): after an
// `await`, an async body touches `context`, `ref` or `setState` only after a
// check that the widget is still there.
//
// There is no parser: the source is read with comments and string contents
// blanked out (source_scanner.dart), and a small walker follows the statements
// of each async body (a method, a function, a closure) with one bit of state,
// «the widget is known to be there». The bit is true at the start of a body; an
// `await` clears it (after its operand is evaluated: `await ref.read(p.future)`
// reads `ref` before the gap), and a check sets it again:
//
// - `if (!mounted) return;` (or `!context.mounted`, `!ref.mounted`,
//   `!ref.context.mounted`, a disjunct of `||`, any statement that leaves:
//   `return`, `throw`, `break`, `continue`): for the rest of the block;
// - `if (mounted) …` (or a conjunct of `&&`): for the guarded branch;
// - `if (!await helper()) return;` where `helper` is a `Future<bool>` of the
//   same file whose every `return` is `false` or `… && mounted` (as in the
//   journal of documents).
//
// Branches merge as paths do: after `if` without `else` the bit is the
// conjunction of «before» and «end of the branch»; a branch that leaves does
// not count; a loop whose body has a gap is walked a second time with the state
// of its end; a `catch` or `finally` after a `try` with a gap starts without
// the bit (the error may come after the gap).
//
// A nested function literal is its own body: a sync one (`setState(() {…})`,
// `builder: (context) {…}`) is not followed here, an async one is walked from
// its start, and the callback of `.then` / `.whenComplete` is walked as code
// after a gap. A `break` carries its state to the code after its loop or
// `switch`, a `continue` to the next round.
//
// A page split into `part`s is read as one library ([libraries]): the methods
// of `extension _Actions on _PageState` and of a `mixin … on ConsumerState<T>`
// belong to the page, and a call of one of them from another part
// (`await _accountsLoaded()` of the form) is followed too.
import 'source_scanner.dart';

/// A library of `lib/`: a file with its `part`s, as one text.
final class Library {
  Library(this._files) {
    final b = StringBuffer();
    for (final (_, src) in _files) {
      _starts.add(b.length);
      b
        ..write(src)
        ..write('\n');
    }
    text = b.toString();
  }

  final List<(String, String)> _files;
  final _starts = <int>[];

  /// The sources of the files, concatenated.
  late final String text;

  /// The file and the line of [offset] in [text].
  (String, int) locate(int offset) {
    var k = _starts.length - 1;
    while (_starts[k] > offset) {
      k--;
    }
    final (path, src) = _files[k];
    return (path, lineOf(src, offset - _starts[k]));
  }
}

/// The libraries of [sources] (path, source): a file that is a `part of`
/// another goes into that library, in the order of its `part` directives.
List<Library> libraries(Iterable<(String, String)> sources) {
  final all = {for (final (path, src) in sources) path: src};
  final partOf = RegExp(r"^part\s+of\s+'", multiLine: true);
  final part = RegExp(r"^part\s+'([^']+)'\s*;", multiLine: true);
  return [
    for (final MapEntry(key: path, value: src) in all.entries)
      if (!partOf.hasMatch(src))
        Library([
          (path, src),
          for (final m in part.allMatches(src))
            if (Uri.parse(path).resolve(m[1]!).path case final p
                when all.containsKey(p))
              (p, all[p]!),
        ]),
  ];
}

/// A touch of `context`, `ref` or `setState` past an `await` without a
/// check: what was touched and where.
typedef AsyncGap = ({int offset, String name});

/// The touches of `context`, `ref` and `setState` after an `await` without
/// a check, in [src] (the source of a Dart file).
List<AsyncGap> asyncGaps(String src) {
  final code = blankCommentsAndStrings(src);
  final helpers = _guardHelpers(code);
  final scopes = _Scopes(code);
  final touching = _touchingAtOnce(code, helpers, scopes);
  final walker = _Walker(code, helpers, touching);
  for (final m in RegExp(r'\basync\*?\s*(\{|=>)').allMatches(code)) {
    final open = m.end - m[1]!.length;
    if (m[1] == '{') {
      walker.block(open + 1, closingOf(code, open), true);
    } else {
      walker.expr(open + 2, walker.exprEnd(open + 2), true);
    }
  }
  // `future.then((_) { … })`, `.whenComplete(() …)`: the callback runs
  // after the gap, like the code after an `await`.
  for (final m in RegExp(
    r'\.\s*(then|whenComplete)\s*(<[^()]*>)?\s*\(',
  ).allMatches(code)) {
    final arg = walker.ws(m.end);
    if (arg >= code.length || code[arg] != '(') continue;
    final close = closingOf(code, arg);
    final k = walker.ws(close + 1);
    if (code.startsWith('async', k)) continue; // walked as an async body
    if (k < code.length && code[k] == '{') {
      walker.block(k + 1, closingOf(code, k), false);
    } else if (code.startsWith('=>', k)) {
      walker.expr(k + 2, walker.exprEnd(k + 2), false);
    }
  }
  final gaps =
      walker.gaps.entries.where((e) => scopes.checked(e.key, e.value)).toList()
        ..sort((a, b) => a.key.compareTo(b.key));
  return [for (final e in gaps) (offset: e.key, name: e.value)];
}

/// What `context`, `ref` and `setState` refer to at a place in the code: the
/// innermost function that declares the name as a parameter, otherwise the
/// class. Only the widget's own are checked: a `State` (`context`, `setState`),
/// a `ConsumerState` (and `ref`), a parameter `BuildContext context`,
/// `WidgetRef ref`, `StateSetter setState` (or an untyped `context` /
/// `setState` of a builder). The `Ref` of a provider or a notifier is not the
/// widget's: it lives as long as its provider, and a provider that is gone is
/// not this guard's concern.
final class _Scopes {
  _Scopes(this.c) {
    // Records classes that extend a `State` or a `ConsumerState`, mixins on
    // one, and extensions on such a class (a page split into `part`s:
    // `extension _Actions on _PageState`), whose body belongs to the page.
    final kinds = <String, ({bool state, bool consumer})>{};
    for (final m in RegExp(
      r'\bclass\s+(\w+)[^{;]*?\bextends\s+(\w+)\s*<',
    ).allMatches(c)) {
      final consumer = m[2] == 'ConsumerState';
      final state = consumer || m[2]!.endsWith('State');
      if (state) kinds[m[1]!] = (state: true, consumer: consumer);
    }
    for (final m in RegExp(
      r'(?<![\w$.])(class|mixin|extension)\s[^{;]*\{',
    ).allMatches(c)) {
      final open = m.end - 1;
      final head = m[0]!;
      final on = RegExp(r'\bon\s+(\w+)').firstMatch(head);
      // `extension` without `on` is no declaration (a name, a label)
      if (m[1] == 'extension' && on == null) continue;
      var state = false;
      var consumer = false;
      if (m[1] == 'class') {
        consumer = RegExp(r'\bextends\s+ConsumerState\s*<').hasMatch(head);
        state = consumer || RegExp(r'\bextends\s+\w*State\s*<').hasMatch(head);
      } else if (on != null) {
        final kind = kinds[on[1]];
        consumer = on[1] == 'ConsumerState' || (kind?.consumer ?? false);
        state = consumer || (kind?.state ?? false) || on[1]!.endsWith('State');
      }
      _classes.add((
        start: open,
        end: closingOf(c, open),
        context: state,
        ref: consumer,
        setState: state,
      ));
    }
    for (var i = c.indexOf('('); i >= 0; i = c.indexOf('(', i + 1)) {
      var b = i - 1;
      while (b >= 0 && ' \n\t\r'.contains(c[b])) {
        b--;
      }
      final wordEnd = b + 1;
      while (b >= 0 && RegExp(r'\w').hasMatch(c[b])) {
        b--;
      }
      final before = c.substring(b + 1, wordEnd);
      if (const {'if', 'for', 'while', 'switch', 'catch'}.contains(before)) {
        continue;
      }
      final close = closingOf(c, i);
      var k = _skipWs(close + 1);
      final mod = RegExp(r'(async\*?|sync\*)\b').matchAsPrefix(c, k);
      if (mod != null) k = _skipWs(mod.end);
      final int end;
      if (k < c.length && c[k] == '{') {
        end = closingOf(c, k);
      } else if (c.startsWith('=>', k)) {
        end = _arrowEnd(k + 2);
      } else {
        continue;
      }
      final params = c.substring(i + 1, close);
      for (final name in const ['context', 'ref', 'setState']) {
        final decl = RegExp(
          '(?:([\\w<>?]+)\\s+)?(?<![\\w.\$])$name\\s*(?=[,)}\\]=]|\$)',
        ).firstMatch(params);
        if (decl == null) continue;
        final type = decl[1];
        final widget = switch (name) {
          'ref' => type == 'WidgetRef' || type == 'WidgetRef?',
          'context' =>
            type == null ||
                type.startsWith('BuildContext') ||
                const {'required', 'final'}.contains(type),
          _ =>
            type == null ||
                type.startsWith('StateSetter') ||
                const {'required', 'final'}.contains(type),
        };
        _params.add((start: k, end: end, name: name, widget: widget));
      }
    }
  }

  final String c;
  final _classes =
      <({int start, int end, bool context, bool ref, bool setState})>[];
  final _params = <({int start, int end, String name, bool widget})>[];

  int _skipWs(int i) {
    while (i < c.length && ' \n\t\r'.contains(c[i])) {
      i++;
    }
    return i;
  }

  int _arrowEnd(int i) {
    var depth = 0;
    for (var j = i; j < c.length; j++) {
      final ch = c[j];
      if (ch == '(' || ch == '[' || ch == '{') depth++;
      if (ch == ')' || ch == ']' || ch == '}') {
        if (depth == 0) return j;
        depth--;
      }
      if ((ch == ',' || ch == ';') && depth == 0) return j;
    }
    return c.length;
  }

  /// Whether [name] at [offset] is the widget's own (a call of a function or a
  /// getter that touches it, such as `_refresh()` or `_api`, always is).
  bool checked(int offset, String name) {
    if (!const {'context', 'ref', 'setState'}.contains(name)) return true;
    ({int start, int end, String name, bool widget})? inner;
    for (final p in _params) {
      if (p.name != name || p.start > offset || p.end < offset) continue;
      if (inner == null || p.start > inner.start) inner = p;
    }
    if (inner != null) return inner.widget;
    ({int start, int end, bool context, bool ref, bool setState})? cls;
    for (final k in _classes) {
      if (k.start > offset || k.end < offset) continue;
      if (cls == null || k.start > cls.start) cls = k;
    }
    if (cls == null) return false;
    return switch (name) {
      'context' => cls.context,
      'ref' => cls.ref,
      _ => cls.setState,
    };
  }
}

/// The functions of [code] (methods, local and top-level functions) that touch
/// `context`, `ref` or `setState` before their own check. A call of one of them
/// after a gap without a check (`finally { _refresh(); }`) is a touch too. They
/// are found to a fixpoint, so a function that calls one of them immediately
/// counts as well. Only names are compared: two classes of a file with a method
/// of the same name share the answer.
Set<String> _touchingAtOnce(String code, Set<String> helpers, _Scopes scopes) {
  final probe = _Walker(code, helpers, const {});
  final bodies = <(String, int, int, bool)>[];
  final decl = RegExp(r'(?<![\w$.])([A-Za-z_$][\w$]*)\s*(<[^()]*>)?\s*\(');
  for (final m in decl.allMatches(code)) {
    if (_keywords.contains(m[1])) continue;
    final body = probe.bodyAt(m.end - 1);
    if (body != null) bodies.add((m[1]!, body.$1, body.$2, body.$3));
  }
  // Getters are recorded as `get:_api`
  // (`VatApi get _api => ref.read(vatApiProvider);`).
  for (final m in RegExp(
    r'\bget\s+([A-Za-z_$][\w$]*)\s*(=>|\{)',
  ).allMatches(code)) {
    final open = m.end - m[2]!.length;
    bodies.add(
      m[2] == '{'
          ? ('get:${m[1]}', open + 1, closingOf(code, open), true)
          : ('get:${m[1]}', open + 2, probe.exprEnd(open + 2), false),
    );
  }
  var touching = <String>{};
  for (var round = 0; round < 4; round++) {
    final next = <String>{};
    for (final (name, start, end, block) in bodies) {
      if (next.contains(name)) continue;
      Set<int> touches(bool entry) {
        final w = _Walker(code, helpers, touching);
        if (block) {
          w.block(start, end, entry);
        } else {
          w.expr(start, end, entry);
        }
        return {
          for (final e in w.gaps.entries)
            if (scopes.checked(e.key, e.value)) e.key,
        };
      }

      if (touches(false).difference(touches(true)).isNotEmpty) next.add(name);
    }
    final stable = next.length == touching.length && next.containsAll(touching);
    touching = next;
    if (stable) break;
  }
  return touching;
}

const _keywords = {
  'if',
  'for',
  'while',
  'switch',
  'catch',
  'on',
  'return',
  'assert',
  'super',
  'this',
  'await',
  'throw',
  'new',
  'const',
  'final',
  'var',
  'when',
};

final _ident = RegExp(r'[A-Za-z_$][\w$]*');

/// `Future<bool>` methods of [code] that answer `false` once the widget has
/// gone: each `return` of the body is `false` or ends with `&& mounted`.
Set<String> _guardHelpers(String code) {
  final found = <String>{};
  final decl = RegExp(r'Future<bool>\s+(\w+)\s*\(');
  for (final m in decl.allMatches(code)) {
    final close = closingOf(code, m.end - 1);
    final body = RegExp(r'^\s*async\s*\{')
        .firstMatch(code.substring(close + 1));
    if (body == null) continue;
    final open = close + body.end;
    final text = code.substring(open, closingOf(code, open - 1));
    final returns = RegExp(r'\breturn\b([^;]*);').allMatches(text).toList();
    if (returns.isEmpty) continue;
    final ok = returns.every((r) {
      final v = r[1]!.trim();
      return v == 'false' || RegExp(r'&&\s*mounted$').hasMatch(v);
    });
    if (ok) found.add(m[1]!);
  }
  return found;
}

/// `null` means that every path has left (`return`, `throw` …).
typedef _State = bool?;

_State _merge(_State a, _State b) => a == null
    ? b
    : b == null
    ? a
    : a && b;

enum _Guard { none, gone, there }

final class _Walker {
  _Walker(this.c, this.helpers, this.touching);

  final String c;
  final Set<String> helpers;

  /// Functions that touch the widget immediately (see [_touchingAtOnce]).
  final Set<String> touching;
  final gaps = <int, String>{};
  var _awaits = 0;

  /// The states at the `break`s of the loops and `switch`es being walked
  /// (innermost last) and at the `continue`s of the loops. A `break` leaves for
  /// the code after its statement and a `continue` for the next round, each
  /// with the state it had, not checked.
  final _breaks = <_State>[];
  final _continues = <_State>[];

  bool _isIdentChar(int i) {
    if (i < 0 || i >= c.length) return false;
    final u = c.codeUnitAt(i);
    return (u >= 48 && u <= 57) || _isIdentStart(u);
  }

  static bool _isIdentStart(int u) =>
      (u >= 65 && u <= 90) || (u >= 97 && u <= 122) || u == 95 || u == 36;

  int ws(int i) {
    while (i < c.length &&
        (c[i] == ' ' || c[i] == '\n' || c[i] == '\t' || c[i] == '\r')) {
      i++;
    }
    return i;
  }

  String? wordAt(int i) {
    if (i >= c.length || _isIdentChar(i - 1)) return null;
    final m = _ident.matchAsPrefix(c, i);
    return m?[0];
  }

  int _wsBack(int i) {
    while (i >= 0 &&
        (c[i] == ' ' || c[i] == '\n' || c[i] == '\t' || c[i] == '\r')) {
      i--;
    }
    return i;
  }

  /// The word that ends at or before [i] (whitespace skipped).
  String _wordBefore(int i) {
    var j = _wsBack(i);
    final end = j + 1;
    while (j >= 0 && _isIdentChar(j)) {
      j--;
    }
    return c.substring(j + 1, end);
  }

  /// Walks the statements in [from, to).
  _State block(int from, int to, _State s) {
    var i = from;
    while (true) {
      i = ws(i);
      if (i >= to) return s;
      // Unreachable code after a `return`: still walk it from «there».
      s ??= true;
      final (next, after) = statement(i, to, s);
      i = next;
      s = after;
    }
  }

  /// One statement at [i]: the offset after it and the state after it.
  (int, _State) statement(int i, int to, bool s) {
    i = ws(i);
    if (i >= to) return (to, s);
    if (c[i] == ';') return (i + 1, s);
    if (c[i] == '{') {
      final close = closingOf(c, i);
      return (close + 1, block(i + 1, close, s));
    }
    final word = wordAt(i);
    switch (word) {
      case 'if':
        return _if(i + 2, to, s);
      case 'for':
      case 'while':
        return _loop(i + word!.length, to, s, word == 'while');
      case 'do':
        return _do(i + 2, to, s);
      case 'try':
        return _try(i + 3, to, s);
      case 'switch':
        final open = ws(i + 6);
        if (c[open] == '(') return _switch(open, to, s);
      case 'return':
      case 'throw':
      case 'yield':
        final (end, _) = _exprStatement(i + word!.length, to, s);
        return (end, word == 'yield' ? s : null);
      case 'break':
      case 'continue':
      case 'rethrow':
        final jumps = word == 'break'
            ? _breaks
            : word == 'continue'
            ? _continues
            : null;
        if (jumps != null && jumps.isNotEmpty) {
          jumps.last = _merge(jumps.last, s);
        }
        final end = c.indexOf(';', i);
        return (end < 0 ? to : end + 1, null);
      case 'await':
        // `await for (…)`
        final f = ws(i + 5);
        if (wordAt(f) == 'for') {
          _awaits++;
          return _loop(f + 3, to, false, false);
        }
    }
    final (end, after) = _exprStatement(i, to, s);
    return (end, after);
  }

  /// An expression statement (or a declaration) from [i] to its `;`; a
  /// local function ends at its body.
  (int, bool) _exprStatement(int i, int to, bool s) {
    final end = _statementEnd(i, to);
    final after = expr(i, end.$1, s);
    return (end.$2, after);
  }

  /// The end of the expression of a statement at [i] and the offset after
  /// the statement.
  (int, int) _statementEnd(int i, int to) {
    var depth = 0;
    var j = i;
    while (j < to) {
      final ch = c[j];
      if (ch == '(' && depth == 0) {
        final fn = _functionAt(j);
        if (fn != null) {
          // A local function declaration ends with its block body.
          if (fn.$2 && _localDecl.hasMatch(c.substring(i, j).trim())) {
            return (fn.$1, fn.$1);
          }
          j = fn.$1;
          continue;
        }
      }
      if (ch == '(' || ch == '[' || ch == '{') depth++;
      if (ch == ')' || ch == ']' || ch == '}') depth--;
      if (ch == ';' && depth <= 0) return (j, j + 1);
      if (depth < 0) return (j, j);
      j++;
    }
    return (to, to);
  }

  /// The head of a local function declaration: an optional type, then the name;
  /// not `final f =`, `return`, `await` ….
  static final _localDecl = RegExp(
    r'^(?!(return|await|throw|yield|final|var|const|late|else)\b)'
    r'([\w$<>?,\s\[\]()]*[\w$>?\])]\s+)?[\w$]+\s*(<[^()]*>)?$',
  );

  /// The body of the function whose parameter list opens at [paren]: its start
  /// and end (the inside of the braces of a block, or the expression of `=>`)
  /// and whether it is a block.
  (int, int, bool)? bodyAt(int paren) {
    if (_functionAt(paren) == null) return null;
    var k = ws(closingOf(c, paren) + 1);
    final mod = RegExp(r'(async\*?|sync\*)\b').matchAsPrefix(c, k);
    if (mod != null) k = ws(mod.end);
    if (c[k] == '{') return (k + 1, closingOf(c, k), true);
    return (k + 2, exprEnd(k + 2), false);
  }

  /// For a function literal or a local function whose parameter list opens at
  /// [paren], returns the offset after its body and whether the body is a
  /// block.
  (int, bool)? _functionAt(int paren) {
    if (const {
      'switch',
      'if',
      'for',
      'while',
      'catch',
    }.contains(_wordBefore(paren - 1))) {
      return null;
    }
    final close = closingOf(c, paren);
    var k = ws(close + 1);
    final mod = RegExp(r'(async\*?|sync\*)\b').matchAsPrefix(c, k);
    if (mod != null) k = ws(mod.end);
    if (k < c.length && c[k] == '{') return (closingOf(c, k) + 1, true);
    if (c.startsWith('=>', k)) return (exprEnd(k + 2), false);
    return null;
  }

  /// The end of an expression at [i] that stops at a top-level `,` `;` or
  /// closing bracket (the body of an arrow function).
  int exprEnd(int i) {
    var depth = 0;
    for (var j = i; j < c.length; j++) {
      final ch = c[j];
      if (ch == '(' || ch == '[' || ch == '{') depth++;
      if (ch == ')' || ch == ']' || ch == '}') {
        if (depth == 0) return j;
        depth--;
      }
      if ((ch == ',' || ch == ';') && depth == 0) return j;
    }
    return c.length;
  }

  /// The end of the operand of `await` at [i]: a primary and its postfix
  /// selectors (`.name`, `?.name`, `(…)`, `[…]`, `!`, `<T>(…)`).
  int _operandEnd(int i) {
    var j = ws(i);
    if (j >= c.length) return j;
    if (c[j] == '(' || c[j] == '[') {
      j = closingOf(c, j) + 1;
    } else if (c[j] == '!' || c[j] == '-') {
      return _operandEnd(j + 1);
    } else {
      final w = wordAt(j);
      if (w == null) return j;
      if (w == 'await') return _operandEnd(j + 5);
      j += w.length;
    }
    while (j < c.length) {
      final k = ws(j);
      if (k >= c.length) return k;
      if (c[k] == '(' || c[k] == '[') {
        j = closingOf(c, k) + 1;
      } else if (c[k] == '!' && !c.startsWith('!=', k)) {
        j = k + 1;
      } else if (c[k] == '.' || c.startsWith('?.', k)) {
        final n = ws(k + (c[k] == '.' ? 1 : 2));
        final w = wordAt(n);
        if (w == null) return j;
        j = n + w.length;
      } else if (c[k] == '<') {
        var depth = 0;
        var gt = k;
        for (; gt < c.length; gt++) {
          if (c[gt] == '<') depth++;
          if (c[gt] == '>') depth--;
          if (depth == 0 || c[gt] == ';' || c[gt] == '{') break;
        }
        final next = ws(gt + 1);
        if (depth == 0 && next < c.length && c[next] == '(') {
          j = next;
        } else {
          return j;
        }
      } else {
        return j;
      }
    }
    return j;
  }

  /// Walks an expression in [from, to): records touches without the check,
  /// returns the state after it.
  bool expr(int from, int to, bool s) {
    // `mounted && …`, `!mounted || …`: the rest of the expression runs
    // only while the widget is there (the state after it is unchanged).
    var cover = false;
    // Tracks the open conditionals `c ? a : b`: the bracket depth they are at,
    // the state before the branches and the state at the end of `a` (once `:`
    // is passed). `b` starts from the state before the branches; after the
    // conditional the two ends merge.
    var depth = 0;
    final ternaries = <({int depth, bool before, bool? then})>[];
    void closeTernaries(int atDepth) {
      while (ternaries.isNotEmpty && ternaries.last.depth >= atDepth) {
        final t = ternaries.removeLast();
        if (t.then != null) s = s && t.then!;
      }
    }

    var j = from;
    while (j < to) {
      final ch = c[j];
      if (ch == '(') {
        final fn = _functionAt(j);
        if (fn != null) {
          j = fn.$1;
          continue;
        }
      }
      if (ch == '(' || ch == '[' || ch == '{') {
        depth++;
        j++;
        continue;
      }
      if (ch == ')' || ch == ']' || ch == '}') {
        closeTernaries(depth);
        depth--;
        j++;
        continue;
      }
      if (ch == ',' || ch == ';') {
        closeTernaries(depth);
        j++;
        continue;
      }
      // In `a ? b : c`, the `?` has a space on both sides (a nullable type has
      // none before it).
      if (ch == '?' &&
          j > 0 &&
          ' \n'.contains(c[j - 1]) &&
          j + 1 < c.length &&
          ' \n'.contains(c[j + 1])) {
        ternaries.add((depth: depth, before: s, then: null));
        j++;
        continue;
      }
      if (ch == ':' &&
          ternaries.isNotEmpty &&
          ternaries.last.depth == depth &&
          ternaries.last.then == null &&
          !c.startsWith('::', j)) {
        final t = ternaries.removeLast();
        ternaries.add((depth: depth, before: t.before, then: s));
        s = t.before;
        j++;
        continue;
      }
      if (!_isIdentStart(ch.codeUnitAt(0)) || _isIdentChar(j - 1)) {
        j++;
        continue;
      }
      final w = _ident.matchAsPrefix(c, j)![0]!;
      final dot = _wsBack(j - 1);
      // `a.ref`, `a?.ref` and `a..ref` are members; `...ref` is a spread.
      final member =
          dot >= 0 &&
          c[dot] == '.' &&
          !(dot >= 2 && c.startsWith('...', dot - 2));
      final after = ws(j + w.length);
      if (w == 'mounted') {
        final op = c.startsWith('&&', after)
            ? '&&'
            : c.startsWith('||', after)
            ? '||'
            : null;
        if (op != null && (op == '||') == _negated(j)) cover = true;
      }
      if (!member) {
        switch (w) {
          case 'await':
            final end = _operandEnd(j + 5);
            expr(j + 5, end, s || cover);
            _awaits++;
            s = false;
            cover = false;
            j = end;
            continue;
          case 'context':
          case 'ref':
            final label =
                after < c.length &&
                c[after] == ':' &&
                !c.startsWith('::', after);
            // `final context = ctx.context;` declares a local
            final declared =
                c.startsWith('=', after) && !c.startsWith('==', after);
            final check = RegExp(r'(\?)?\.\s*(context\s*\.\s*)?mounted\b')
                .matchAsPrefix(c, after);
            if (!label && !declared && check == null && !s && !cover) {
              gaps[j] = w;
            }
          case 'setState':
            if (after < c.length && c[after] == '(' && !s && !cover) {
              gaps[j] = w;
            }
        }
      }
      // Matches a read (not a declaration, an assignment or a label) of a
      // getter that touches the widget immediately (`_api` of
      // `get _api => ref.read(…)`).
      if ((!member || c.startsWith('this', _wsBack(dot - 1) - 3)) &&
          touching.contains('get:$w') &&
          !c.startsWith('get', _wsBack(j - 1) - 2) &&
          !(after < c.length && (c[after] == ':' || c[after] == '(')) &&
          !(c.startsWith('=', after) && !c.startsWith('==', after)) &&
          !s &&
          !cover) {
        gaps[j] = w;
      }
      // Matches a call of a function that touches the widget immediately.
      if ((!member || c.startsWith('this', _wsBack(dot - 1) - 3)) &&
          touching.contains(w) &&
          w != 'setState' &&
          after < c.length &&
          c[after] == '(' &&
          _functionAt(after) == null &&
          !s &&
          !cover) {
        gaps[j] = '$w()';
      }
      j += w.length;
    }
    closeTernaries(0);
    return s;
  }

  /// Whether `mounted` at [at] (or the `x.mounted` it ends) is under `!`.
  bool _negated(int at) {
    var k = _wsBack(at - 1);
    // Walk back over `context.`, `ref.context.`, `this.`.
    while (k >= 0 && c[k] == '.') {
      k = _wsBack(k - 1);
      while (k >= 0 && _isIdentChar(k)) {
        k--;
      }
      k = _wsBack(k);
    }
    return k >= 0 && c[k] == '!';
  }

  _Guard _classify(int from, int to) {
    var cond = c.substring(from, to).trim();
    // In `x case P when g`, the branch runs when `g` holds.
    final when = RegExp(r'\bcase\b.*\bwhen\b').firstMatch(cond);
    if (when != null) {
      cond = cond.substring(when.end).trim();
      return _classify(from + c.substring(from, to).indexOf(cond), to) ==
              _Guard.there
          ? _Guard.there
          : _Guard.none;
    }
    final parts = _split(cond, '||');
    const mounted =
        r'((this|context|ref|ref\s*\.\s*context|\w+)\s*\.\s*)?mounted';
    final gone = RegExp('^!\\s*$mounted\$');
    final helper = RegExp(r'^!\s*await\s+(\w+)\s*\(');
    if (parts.any(
      (p) =>
          gone.hasMatch(p) ||
          (helper.firstMatch(p) != null &&
              helpers.contains(helper.firstMatch(p)![1]) &&
              closingOf(p, p.indexOf('(')) == p.length - 1),
    )) {
      return _Guard.gone;
    }
    if (parts.length == 1) {
      final there = RegExp('^$mounted\$');
      if (_split(cond, '&&').any(there.hasMatch)) return _Guard.there;
    }
    return _Guard.none;
  }

  /// Top-level operands of [op] in [cond], trimmed.
  List<String> _split(String cond, String op) {
    final out = <String>[];
    var depth = 0;
    var start = 0;
    for (var i = 0; i < cond.length; i++) {
      final ch = cond[i];
      if (ch == '(' || ch == '[' || ch == '{') depth++;
      if (ch == ')' || ch == ']' || ch == '}') depth--;
      if (depth == 0 && cond.startsWith(op, i)) {
        out.add(cond.substring(start, i).trim());
        start = i + op.length;
        i += op.length - 1;
      }
    }
    out.add(cond.substring(start).trim());
    return out;
  }

  (int, _State) _if(int i, int to, bool s) {
    final open = ws(i);
    final close = closingOf(c, open);
    final sc = expr(open + 1, close, s);
    final guard = _classify(open + 1, close);
    final (thenEnd, thenState) = statement(
      close + 1,
      to,
      guard == _Guard.there ? true : sc,
    );
    final elseState = guard == _Guard.gone ? true : sc;
    final k = ws(thenEnd);
    if (wordAt(k) == 'else') {
      final (elseEnd, e) = statement(k + 4, to, elseState);
      return (elseEnd, _merge(thenState, e));
    }
    return (thenEnd, _merge(thenState, elseState));
  }

  (int, _State) _loop(int i, int to, bool s, bool isWhile) {
    final open = ws(i);
    final close = closingOf(c, open);
    final awaitsBefore = _awaits;
    final sh = expr(open + 1, close, s);
    final guard = isWhile ? _classify(open + 1, close) : _Guard.none;
    final entry = guard == _Guard.there ? true : sh;
    _breaks.add(null);
    _continues.add(null);
    var (end, e) = statement(close + 1, to, entry);
    e = _merge(e, _continues.last);
    if (_awaits != awaitsBefore && e != entry) {
      // The next round starts where this one ended.
      (end, e) = statement(
        close + 1,
        to,
        guard == _Guard.there ? true : sh && (e ?? sh),
      );
      e = _merge(e, _continues.last);
    }
    _continues.removeLast();
    return (end, _merge(_merge(sh, e), _breaks.removeLast()));
  }

  (int, _State) _do(int i, int to, bool s) {
    final awaitsBefore = _awaits;
    _breaks.add(null);
    _continues.add(null);
    var (end, e) = statement(i, to, s);
    e = _merge(e, _continues.last);
    if (_awaits != awaitsBefore && e != s) {
      (end, e) = statement(i, to, s && (e ?? s));
      e = _merge(e, _continues.last);
    }
    _continues.removeLast();
    final breaks = _breaks.removeLast();
    final w = ws(end);
    if (wordAt(w) == 'while') {
      final open = ws(w + 5);
      final close = closingOf(c, open);
      final after = expr(open + 1, close, e ?? s);
      final semi = c.indexOf(';', close);
      return (semi < 0 ? to : semi + 1, _merge(after, breaks));
    }
    return (end, _merge(e, breaks));
  }

  (int, _State) _try(int i, int to, bool s) {
    final awaitsBefore = _awaits;
    var (end, state) = statement(i, to, s);
    var gap = _awaits != awaitsBefore;
    while (true) {
      final k = ws(end);
      final w = wordAt(k);
      if (w == 'on' || w == 'catch') {
        var body = k;
        if (w == 'on') {
          // `on Type catch (e) {` or `on Type {`
          body = c.indexOf('{', k);
          final catchAt = RegExp(r'\bcatch\b').firstMatch(c.substring(k, body));
          if (catchAt != null) {
            body = c.indexOf(
              '{',
              closingOf(c, c.indexOf('(', k + catchAt.start)),
            );
          }
        } else {
          body = c.indexOf('{', closingOf(c, c.indexOf('(', k)));
        }
        final before = _awaits;
        final (cEnd, cs) = statement(body, to, gap ? false : s);
        gap = gap || _awaits != before;
        state = _merge(state, cs);
        end = cEnd;
        continue;
      }
      if (w == 'finally') {
        final (fEnd, fs) = statement(k + 7, to, gap ? false : s);
        if (fs == null || state == null) return (fEnd, null);
        return (fEnd, state && fs);
      }
      return (end, state);
    }
  }

  (int, _State) _switch(int open, int to, bool s) {
    final close = closingOf(c, open);
    final sh = expr(open + 1, close, s);
    final bodyOpen = ws(close + 1);
    if (bodyOpen >= c.length || c[bodyOpen] != '{') return (close + 1, sh);
    final bodyClose = closingOf(c, bodyOpen);
    _State out = sh;
    _State cur = sh;
    _breaks.add(null);
    var j = bodyOpen + 1;
    while (true) {
      j = ws(j);
      if (j >= bodyClose) break;
      final w = wordAt(j);
      if (w == 'case' || w == 'default') {
        out = _merge(out, cur);
        cur = sh;
        // The `:` that ends the label, outside brackets.
        var depth = 0;
        var k = j + w!.length;
        for (; k < bodyClose; k++) {
          final ch = c[k];
          if (ch == '(' || ch == '[' || ch == '{') depth++;
          if (ch == ')' || ch == ']' || ch == '}') depth--;
          if (ch == ':' && depth == 0) break;
        }
        j = k + 1;
        continue;
      }
      final (next, after) = statement(j, bodyClose, cur ?? true);
      j = next;
      cur = after;
    }
    return (bodyClose + 1, _merge(_merge(out, cur), _breaks.removeLast()));
  }
}

/// The name of the function that contains [offset] in [src]: the nearest
/// enclosing declaration `name(…) [async] {` that is not a closure or a control
/// statement; `''` at the top level.
String enclosingFunction(String src, int offset) {
  final code = blankCommentsAndStrings(src);
  // `name(…) [async] {`: the parameter list by its brackets, as it may hold
  // braces itself (`{bool again = false}`)
  final decl = RegExp(r'(?<![\w$.])([A-Za-z_$][\w$]*)\s*(<[^()]*>)?\s*\(');
  final body = RegExp(r'\s*((async\*?|sync\*)\s*)?\{');
  var best = '';
  var bestStart = -1;
  for (final m in decl.allMatches(code)) {
    if (m.start > offset) break;
    final name = m[1]!;
    if (const {'if', 'for', 'while', 'switch', 'catch', 'on'}.contains(name)) {
      continue;
    }
    final b = body.matchAsPrefix(code, closingOf(code, m.end - 1) + 1);
    if (b == null) continue;
    final open = b.end - 1;
    final close = closingOf(code, open);
    if (open < offset && close > offset && m.start > bestStart) {
      best = name;
      bestStart = m.start;
    }
  }
  return best;
}

int lineAt(String src, int offset) => lineOf(src, offset);
