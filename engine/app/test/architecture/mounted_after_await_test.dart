// Architecture guard for the async gap: after an `await`, code touches
// `context`, `ref` or `setState` only after checking that the widget is still
// there: `if (!mounted) return;`, `if (!context.mounted) return;`,
// `if (mounted) …`, or a helper in the same file that returns `false` once the
// widget is gone (`if (!await _reload()) return;`, the journal of documents).
// Without the check, a page that went away while the server was responding (the
// form it lay under closed, or Ctrl+K led elsewhere) throws «Using "ref" when a
// widget is about to or has been unmounted is unsafe» or «setState() called
// after dispose()», which the browser shows as a bare «Error».
//
// The walker (async_gap.dart) follows the statements of every async body under
// `lib/`: a method of a `State` or `ConsumerState`, a function that takes a
// `BuildContext` or a `WidgetRef`, an async closure of a `build`.
import 'package:flutter_test/flutter_test.dart';

import 'async_gap.dart';
import 'source_scanner.dart';

void main() {
  test('after an await no body touches context, ref or setState without '
      'a check of mounted', () {
    final found = <String>[];
    // A page split into `part`s is one library: its extensions belong to the
    // page, and their methods are followed from every part.
    for (final library in libraries(libSources())) {
      for (final g in asyncGaps(library.text)) {
        final (path, line) = library.locate(g.offset);
        final fn = enclosingFunction(library.text, g.offset);
        found.add('$path:$line: ${g.name} в $fn');
      }
    }
    expect(
      found,
      isEmpty,
      reason:
          'After an await check that the widget is still there: '
          'if (!mounted) return; (context.mounted outside a State)',
    );
  });

  group('the walker', () {
    List<String> names(String src) => [for (final g in asyncGaps(src)) g.name];
    List<String> scan(String body) =>
        names('class S extends ConsumerState<W> {\n$body\n}');

    test('a touch after an await without a check is found', () {
      expect(
        scan('''
Future<void> go() async {
  await load();
  setState(() {});
  ref.invalidate(p);
  Navigator.of(context).pop();
}'''),
        ['setState', 'ref', 'context'],
      );
    });

    test('touches before the gap and in the operand of await pass', () {
      expect(
        scan('''
Future<void> go() async {
  final n = ref.read(p.notifier);
  setState(() => busy = true);
  await showDialog<bool>(context: context, builder: (context) => X(context));
}
Future<void> again() async {
  final v = await ref.read(p.future);
}'''),
        isEmpty,
      );
    });

    test('if (!mounted) return; covers the rest of the block', () {
      expect(
        scan('''
Future<void> go() async {
  await load();
  if (!mounted) return;
  setState(() {});
  await save();
  if (!context.mounted || closed) { return; }
  ref.invalidate(p);
  await again();
  if (!ref.mounted) throw StateError('x');
  ref.read(p);
}'''),
        isEmpty,
      );
    });

    test('if (mounted) covers only its branch', () {
      expect(
        scan('''
Future<void> go() async {
  await load();
  if (mounted) setState(() {});
  if (ok && mounted) {
    ref.invalidate(p);
  } else {
    showSnack(context);
  }
  setState(() {});
}'''),
        ['context', 'setState'],
      );
    });

    test('a check that does not leave covers nothing', () {
      expect(
        scan('''
Future<void> go() async {
  await load();
  if (!mounted) log('gone');
  setState(() {});
}'''),
        ['setState'],
      );
    });

    test('a gap in a branch reaches the code after it', () {
      expect(
        scan('''
Future<void> go() async {
  if (dirty) {
    await save();
  }
  ref.invalidate(p);
}'''),
        ['ref'],
      );
    });

    test('a catch after a try with a gap starts without the check', () {
      expect(
        scan('''
Future<void> go() async {
  try {
    await save();
    if (!mounted) return;
    setState(() {});
  } on RpcException catch (e) {
    showErrorSnack(context, e);
  } catch (e) {
    if (!mounted) return;
    showErrorSnack(context, e);
  } finally {
    setState(() => busy = false);
  }
}'''),
        ['context', 'setState'],
      );
    });

    test('a loop with a gap: the next round starts after it', () {
      expect(
        scan('''
Future<void> go() async {
  for (final x in xs) {
    ref.read(p);
    await save(x);
  }
  while (more) {
    if (!mounted) return;
    ref.read(p);
    await next();
  }
}'''),
        ['ref'],
      );
    });

    test('a sync closure is not followed, an async one is its own body', () {
      expect(
        scan('''
Widget build(BuildContext context) => Button(
  onPressed: () async {
    await save();
    if (!context.mounted) return;
    ref.invalidate(p);
  },
  onLong: () async {
    await save();
    ScaffoldMessenger.of(context);
  },
);'''),
        ['context'],
      );
    });

    test('a helper that answers false once the widget has gone is a check', () {
      expect(
        scan('''
Future<bool> _reload() async {
  await load();
  return shown && mounted;
}
Future<void> go() async {
  if (!await _reload()) return;
  setState(() {});
}'''),
        isEmpty,
      );
    });

    test('named labels, member access and checks are not touches', () {
      expect(
        scan('''
Future<void> go() async {
  await load();
  final ok = context.mounted && widget.ref != null;
  call(context: null, ref: null);
}'''),
        isEmpty,
      );
    });

    test('a switch: each case starts from the state before it', () {
      expect(
        scan('''
Future<void> go() async {
  switch (await ask()) {
    case A():
      if (!mounted) return;
      setState(() {});
    case B():
      ref.read(p);
  }
}'''),
        ['ref'],
      );
    });
    test('the callback of then and whenComplete runs after the gap', () {
      expect(
        scan('''
void go() {
  load().then((_) {
    if (mounted) setState(() {});
  });
  load().then((_) => ref.invalidate(p));
  load().whenComplete(() => setState(() {}));
}'''),
        ['ref', 'setState'],
      );
    });

    test('the branches of a conditional start from the state before it', () {
      expect(
        scan('''
Future<void> go() async {
  final v = here ? await load() : await withPassword(context, ref);
  final w = mounted && ok ? ref.read(p) : null;
  if (!mounted || !(ModalRoute.of(context)?.isCurrent ?? true)) return;
  if (x case final s? when mounted) {
    ref.read(s);
  }
}'''),
        isEmpty,
      );
    });

    test('a call of a method that touches the widget at once is a touch', () {
      expect(
        scan('''
void _refresh() {
  ref.invalidate(p);
}
Future<void> _quiet() async {
  if (!mounted) return;
  ref.invalidate(p);
}
void _touchesThroughRefresh() => _refresh();
Future<void> go() async {
  try {
    await close();
  } finally {
    _refresh();
  }
  await _quiet();
  _touchesThroughRefresh();
}'''),
        ['_refresh()', '_touchesThroughRefresh()'],
      );
    });

    test('reading a getter that touches the widget at once is a touch', () {
      expect(
        scan('''
VatApi get _api => ref.read(vatApiProvider);
String get _label => 'x';
Future<void> go() async {
  final api = _api;
  await api.save();
  _label;
  await _api.submit();
  call(_api: 1);
}'''),
        ['_api'],
      );
    });

    test('the Ref of a provider and of a notifier is not the widget\'s', () {
      expect(
        names('''
final p = FutureProvider((ref) async {
  final a = await ref.watch(apiProvider).load();
  return ref.read(other);
});
class N extends Notifier<int> {
  Future<void> go() async {
    await save();
    ref.invalidate(p);
  }
}
class Plain extends State<W> {
  Future<void> go() async {
    await save();
    ref.read(p); // not a ConsumerState: `ref` is something else
  }
}'''),
        isEmpty,
      );
    });

    test(
      'a break leaves with its state, a continue goes to the next round',
      () {
        expect(
          scan('''
Future<void> go() async {
  for (final x in xs) {
    await save(x);
    if (!mounted) break;
    ref.read(p);
  }
  ref.invalidate(p);
}
Future<void> again() async {
  switch (x) {
    case 1:
      await save();
      break;
  }
  setState(() {});
}
Future<void> next() async {
  for (final x in xs) {
    setState(() {});
    if (x) {
      await save();
      continue;
    }
  }
}
Future<void> checked() async {
  for (final x in xs) {
    await save(x);
    if (!mounted) return;
    if (x) break;
  }
  setState(() {});
}'''),
          ['ref', 'setState', 'setState'],
        );
      },
    );

    test('an extension on a page and a mixin on a State are the page\'s', () {
      expect(
        names('''
class _PageState extends ConsumerState<Page> {}
extension _Actions on _PageState {
  Future<void> go() async {
    await save();
    ref.invalidate(p);
  }
}
mixin Printing<T extends ConsumerStatefulWidget> on ConsumerState<T> {
  Future<void> go() async {
    await save();
    if (!mounted) return;
    ref.invalidate(p);
  }
  Future<void> again() async {
    await save();
    setState(() {});
  }
}
class _ListState extends State<ListPage> {}
extension _ListActions on _ListState {
  Future<void> go() async {
    await save();
    ref.read(p); // a State has no ref: something else
    Navigator.of(context).pop();
  }
}
class Config {
  final extension = {'a': 1};
}'''),
        ['ref', 'setState', 'context'],
      );
    });

    test('the parts of a library are one text: a method of another part is '
        'followed', () {
      final libs = libraries([
        (
          'lib/a/page.dart',
          "part 'page_actions.dart';\n"
              'class _PageState extends ConsumerState<Page> {\n'
              '  Future<void> go() async {\n'
              '    await save();\n'
              '    _reload();\n'
              '  }\n'
              '}\n',
        ),
        (
          'lib/a/page_actions.dart',
          "part of 'page.dart';\n"
              'extension _Actions on _PageState {\n'
              '  void _reload() => ref.invalidate(p);\n'
              '}\n',
        ),
        ('lib/b/other.dart', 'void f() {}\n'),
      ]);
      expect(libs, hasLength(2));
      final page = libs.first;
      expect(
        [
          for (final g in asyncGaps(page.text))
            (
              page.locate(g.offset),
              g.name,
              enclosingFunction(page.text, g.offset),
            ),
        ],
        [(('lib/a/page.dart', 5), '_reload()', 'go')],
      );
    });

    test(
      'the function of a finding is named when its parameters have braces',
      () {
        const src = '''
class S extends ConsumerState<W> {
  Future<void> go(int a, {bool again = false}) async {
    await save();
    ref.read(p);
  }
}''';
        final g = asyncGaps(src).single;
        expect(enclosingFunction(src, g.offset), 'go');
      },
    );

    test('a WidgetRef or BuildContext parameter is the widget\'s', () {
      expect(
        names('''
Future<void> open(BuildContext context, WidgetRef ref) async {
  await save();
  ref.invalidate(p);
}
class V extends ConsumerWidget {
  Widget build(BuildContext context, WidgetRef ref) => Button(
    onPressed: () async {
      await save();
      if (context.mounted) ref.invalidate(p);
      Navigator.of(context).pop();
    },
  );
}'''),
        ['ref', 'context'],
      );
    });
  });
}
