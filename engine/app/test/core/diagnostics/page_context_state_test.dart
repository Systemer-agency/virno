// The single way a page tells what it shows (`PageContextState`): what it costs
// while nobody listens, how often it is collected while a module listens, and
// that a page that has gone is no longer on the screen.
import 'package:flutter/widgets.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/diagnostics/client_diagnostics.dart';
import 'package:oblik/core/diagnostics/page_context_state.dart';
import 'package:oblik/shell/router.dart';
import 'package:oblik/shell/screen_context.dart';

/// A page with a document: each [type] is a key typed into it.
final class _Page extends StatefulWidget {
  const _Page({super.key});

  @override
  State<_Page> createState() => _PageState();
}

final class _PageState extends State<_Page> with PageContextState<_Page> {
  /// How many times the page was asked what it shows.
  int collected = 0;
  int _typed = 0;

  void type() => setState(() => _typed++);

  @override
  PageContext get pageContext {
    collected++;
    return PageContext(
      kind: 'document',
      title: 'Видаткова накладна',
      data: {
        'type': 'trade.sales_invoice',
        'id': 'd1',
        'version': 1,
        'comment': 'к' * _typed,
        'unsavedChanges': _typed > 0,
      },
    );
  }

  @override
  Widget build(BuildContext context) => const SizedBox();
}

void main() {
  setUp(ClientDiagnostics.instance.clear);
  tearDown(ClientDiagnostics.instance.clear);

  /// The screen context of the modules without the app: no router, the
  /// pages and the calls are still heard.
  ProviderContainer container() {
    final c = ProviderContainer(
      overrides: [
        routerProvider.overrideWith((ref) => throw StateError('no router')),
      ],
    );
    addTearDown(c.dispose);
    return c;
  }

  testWidgets('nobody listens: keys typed into a page never collect what '
      'it shows', (tester) async {
    final page = GlobalKey<_PageState>();
    await tester.pumpWidget(_Page(key: page));
    // The screen context exists, but no module listens to it.
    container().read(screenContextProvider);
    for (var i = 0; i < 20; i++) {
      page.currentState!.type();
      await tester.pump();
    }
    expect(page.currentState!.collected, 0);
  });

  testWidgets('a module listens: what the page shows is collected once a '
      'frame, not once a key; after it stops listening — never', (
    tester,
  ) async {
    final page = GlobalKey<_PageState>();
    await tester.pumpWidget(_Page(key: page));
    final reader = container().read(screenContextProvider);
    var heard = 0;
    void listener() => heard++;
    reader.changes.addListener(listener);
    final state = page.currentState!;
    final atStart = state.collected;
    for (var i = 0; i < 10; i++) {
      state.type();
    }
    await tester.pump();
    expect(
      state.collected - atStart,
      1,
      reason: 'ten keys in one frame — one comparison',
    );
    expect(heard, 1, reason: 'the first unsaved change');
    state.type();
    await tester.pump();
    expect(heard, 1, reason: 'one more key is no change for a module');
    reader.changes.removeListener(listener);
    final atStop = state.collected;
    for (var i = 0; i < 5; i++) {
      state.type();
      await tester.pump();
    }
    expect(state.collected, atStop, reason: 'nobody listens any more');
  });

  testWidgets('a page that has gone is not on the screen, and its going is '
      'heard once', (tester) async {
    await tester.pumpWidget(const _Page());
    final reader = container().read(screenContextProvider);
    var heard = 0;
    void listener() => heard++;
    reader.changes.addListener(listener);
    addTearDown(() => reader.changes.removeListener(listener));
    expect(reader.read().object?.type, 'trade.sales_invoice');
    await tester.pumpWidget(const SizedBox());
    await tester.pump();
    expect(reader.read().object, isNull);
    expect(ClientDiagnostics.instance.currentPage(), isNull);
    expect(heard, 1);
  });
}
