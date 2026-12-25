import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/async_view/async_view.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/core/ui/error_view/error_view.dart';

import '../../../harness_core/harness.dart';
import '../ds/gallery_harness.dart';

Future<void> _pump(WidgetTester tester, Widget child, {ThemeData? theme}) {
  tester.view.physicalSize = const Size(1280, 700);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  return tester.pumpWidget(
    MaterialApp(
      theme: theme ?? AppTheme.of(),
      home: Scaffold(
        body: Align(
          alignment: Alignment.topLeft,
          child: SizedBox(width: 900, child: child),
        ),
      ),
    ),
  );
}

void main() {
  group('loading states', () {
    testWidgets('CompactAsync keeps its height and shows a small spinner', (
      tester,
    ) async {
      await _pump(
        tester,
        const CompactAsync<String>(
          key: Key('async'),
          value: AsyncLoading(),
          data: Text.new,
        ),
      );
      final screen = ScreenHarness(tester);
      expect(
        screen.byKey(AsyncViewHarness.kind, const Key('async')).size.height,
        CompactLoading.defaultHeight,
      );
      final spinner = screen.firstOfType<DsSpinner>().size;
      expect(spinner, const Size.square(DsSize.iconMd));
    });

    testWidgets('CompactAsync shows data and a compact error with retry', (
      tester,
    ) async {
      var retried = 0;
      await _pump(
        tester,
        Column(
          children: [
            const CompactAsync<String>(
              value: AsyncData('Готово'),
              data: Text.new,
            ),
            CompactAsync<String>(
              value: AsyncError(const UserError('Збій'), StackTrace.empty),
              data: Text.new,
              onRetry: () => retried++,
            ),
          ],
        ),
      );
      final screen = ScreenHarness(tester);
      expect(screen, showsText('Готово'));
      expect(screen, showsText('Збій'));
      final error = screen.first(ErrorPanelHarness.kind);
      expect(error.retryButton.label, 'Повторити');
      await error.retry();
      expect(retried, 1);
    });

    testWidgets('a quick first load (50 ms): no frame of a spinner, the '
        'data at once', (tester) async {
      Widget view(AsyncValue<String> value) => SizedBox(
        height: 400,
        child: AsyncView<String>(
          value: value,
          data: (s) => Text(s, key: const Key('data')),
        ),
      );
      await _pump(tester, view(const AsyncLoading()));
      final screen = ScreenHarness(tester);
      expect(screen.first(AsyncViewHarness.kind).isLoading, isTrue);
      await tester.pump(const Duration(milliseconds: 50));
      expect(screen.first(DsLoadingDelayHarness.kind).isPainted, isFalse);
      await _pump(tester, view(const AsyncData('Дані')));
      // The data shows in that very frame, with no fade.
      expect(screen, showsText('Дані'));
      expect(screen.has(LoadingHarness.kind), isFalse);
      expect(screen.has(DsFadeHarness.kind), isFalse);
    });

    testWidgets('a slow first load (1 s): the spinner past the threshold, '
        'then the data at once', (tester) async {
      Widget view(AsyncValue<String> value) => SizedBox(
        height: 400,
        child: AsyncView<String>(value: value, data: Text.new),
      );
      await _pump(tester, view(const AsyncLoading()));
      final screen = ScreenHarness(tester);
      await tester.pump(DsDuration.loadingDelay ~/ 2);
      expect(screen.first(DsLoadingDelayHarness.kind).isShown, isFalse);
      await tester.pump(const Duration(seconds: 1));
      expect(screen.first(DsLoadingDelayHarness.kind).isShown, isTrue);
      expect(screen.has(DsSpinnerHarness.kind), isTrue);
      await _pump(tester, view(const AsyncData('Дані')));
      expect(screen, showsText('Дані'));
      expect(screen.has(DsSpinnerHarness.kind), isFalse);
    });

    testWidgets('a reload keeps the data on the screen, no spinner', (
      tester,
    ) async {
      var answer = Completer<String>()..complete('Перші');
      final provider = FutureProvider.autoDispose<String>(
        (ref) => answer.future,
      );
      final container = ProviderContainer();
      addTearDown(container.dispose);
      await _pump(
        tester,
        UncontrolledProviderScope(
          container: container,
          child: Consumer(
            builder: (context, ref, _) => SizedBox(
              height: 400,
              child: AsyncView<String>(
                value: ref.watch(provider),
                data: Text.new,
              ),
            ),
          ),
        ),
      );
      await tester.pump();
      final screen = ScreenHarness(tester);
      expect(screen, showsText('Перші'));
      answer = Completer<String>();
      container.invalidate(provider);
      await tester.pump(const Duration(seconds: 1));
      expect(screen, showsText('Перші'));
      expect(screen.has(LoadingHarness.kind), isFalse);
      answer.complete('Другі');
      await tester.pump();
      await tester.pump();
      expect(screen, showsText('Другі'));
    });

    testWidgets('an error of the first load is there at once with '
        '«Повторити»', (tester) async {
      var retried = 0;
      Widget view(AsyncValue<String> value) => SizedBox(
        height: 400,
        child: AsyncView<String>(
          value: value,
          onRetry: () => retried++,
          data: Text.new,
        ),
      );
      await _pump(tester, view(const AsyncLoading()));
      await _pump(
        tester,
        view(AsyncError(const UserError('Збій'), StackTrace.empty)),
      );
      final screen = ScreenHarness(tester);
      expect(screen.first(DsDataSwitcherHarness.kind).state, AsyncState.error);
      expect(screen.has(LoadingHarness.kind), isFalse);
      expect(screen, showsText('Збій'));
      await screen.first(ErrorPanelHarness.kind).retry();
      expect(retried, 1);
    });
  });

  // On a phone held in landscape (844×390), an empty page leaves the state only
  // the height under the top bar and the page title, too little for the icon,
  // the text and the action, so the state scrolls; with room it stays centered.
  group('the empty state of a page', () {
    testWidgets('lower than its content it scrolls to the action without an '
        'overflow', (tester) async {
      var pressed = 0;
      await _pump(
        tester,
        SizedBox(
          height: 120,
          child: EmptyState(
            message: 'Немає жодного запису за цей період',
            action: OutlinedButton(
              onPressed: () => pressed++,
              child: const Text('Створити'),
            ),
          ),
        ),
      );
      final state = ScreenHarness(tester).first(EmptyStateHarness.kind);
      expect(state.size.height, 120);
      await state.action.ensureVisible();
      expect(state.action.rect.bottom, lessThanOrEqualTo(120));
      await state.action.tap();
      expect(pressed, 1);
    });

    testWidgets('with room it is centred as before', (tester) async {
      await _pump(
        tester,
        const SizedBox(
          height: 600,
          child: EmptyState(message: 'Немає записів'),
        ),
      );
      final state = ScreenHarness(tester).first(EmptyStateHarness.kind);
      final mark = state.mark!.rect;
      expect(mark.bottom, lessThan(state.messageRect.top));
      expect((mark.top + state.messageRect.bottom) / 2, closeTo(300, 1));
    });

    testWidgets('of a table: with the pictogram where the body has the room, '
        'one line where it is low', (tester) async {
      Future<EmptyStateHarness> body(double height) async {
        await _pump(
          tester,
          Align(
            alignment: Alignment.topLeft,
            child: SizedBox(
              height: height,
              child: const EmptyState(message: 'Немає записів', dense: true),
            ),
          ),
        );
        return ScreenHarness(tester).first(EmptyStateHarness.kind);
      }

      expect((await body(EmptyState.roomFrom)).mark, isNotNull);
      expect((await body(EmptyState.roomFrom - 1)).mark, isNull);
      expect((await body(2 * DsGrid.rowHeight)).mark, isNull);
    });
  });
}
