// Tests the app's only page transition: the page of an object slides in,
// opaque, over the page that opened it; the page below moves left under a scrim
// and never shows through; going back mirrors this; a menu section appears
// immediately; with system animations off, every page is in place immediately.
// The pages in these tests are made up, and the app test opens a document and a
// card of the made-up proof module.
import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/core/ui/page_transition/page_transition.dart';
import 'package:oblik/shell/routes.dart';

import '../../../harness_core/harness.dart';
import '../../../proof/proof_fixtures.dart';
import '../../../support/fixtures.dart';
import '../../../support/fixtures_auth.dart';
import '../../../support/test_app.dart';
import 'page_transition_harness.dart';

/// A test page: a title and a tile over an empty area, transparent like the
/// app's screens, which stand on the shell.
class _Page extends StatelessWidget {
  const _Page(this.title, {super.key});

  final String title;

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      Text(title),
      // A tile paints its ink on the material under it, so nothing the
      // transition lays over the page may come between them (Flutter checks
      // this in debug mode).
      ListTile(title: Text('Рядок: $title'), onTap: () {}),
      // Not const: built again whenever the page is.
      _Built(title),
      _Entering(title),
      const Expanded(child: SizedBox.expand()),
    ],
  );
}

/// How many times the [_Built] widget of each page was built, by page title: a
/// page that is built anew builds it again.
final _builds = <String, int>{};

/// How many times the list has been built so far.
int get _listBuilds => _builds['Список'] ?? 0;

/// A part of a page that reads the theme, as every screen of the app does:
/// it is built again whenever the page is (re)built or moved in the tree.
class _Built extends StatelessWidget {
  const _Built(this.title);

  final String title;

  @override
  Widget build(BuildContext context) {
    _builds.update(title, (n) => n + 1, ifAbsent: () => 1);
    return ColoredBox(color: Theme.of(context).colorScheme.surface);
  }
}

/// The value of [PageEntrance.pageEntered] in each build of the page, by page
/// title, in order.
final _entered = <String, List<bool>>{};

/// A part of a page that builds its content once the page has come in, as
/// the form of a document and the card of a catalog do.
class _Entering extends StatefulWidget {
  const _Entering(this.title);

  final String title;

  @override
  State<_Entering> createState() => _EnteringState();
}

class _EnteringState extends State<_Entering> with PageEntrance<_Entering> {
  @override
  Widget build(BuildContext context) {
    (_entered[widget.title] ??= []).add(pageEntered);
    return const SizedBox.shrink();
  }
}

const _list = ValueKey('list');
const _section = ValueKey('section');
ValueKey<String> _card(String id) => ValueKey('card:$id');

/// Pumps a made-up app in the program's theme, with its own side menu: `/list`
/// is a section page ([MenuPage], like every menu section), `/list/:id` is the
/// page of an object (`builder:`, like a document and a card), `/other` is
/// another section.
Future<GoRouter> _pumpPages(
  WidgetTester tester, {
  String initial = '/list',
}) async {
  tester.view.physicalSize = WindowSize.phone;
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  _entered.clear();
  final router = GoRouter(
    initialLocation: initial,
    routes: [
      GoRoute(
        path: '/list',
        pageBuilder: (context, state) => MenuPage(
          key: state.pageKey,
          child: const _Page('Список', key: _list),
        ),
        routes: [
          GoRoute(
            path: ':id',
            builder: (context, state) => _Page(
              'Картка ${state.pathParameters['id']}',
              key: _card(state.pathParameters['id']!),
            ),
          ),
        ],
      ),
      GoRoute(
        path: '/other',
        pageBuilder: (context, state) => MenuPage(
          key: state.pageKey,
          child: const _Page('Розділ', key: _section),
        ),
      ),
    ],
  );
  addTearDown(router.dispose);
  await tester.pumpWidget(
    MaterialApp.router(
      theme: AppTheme.of(),
      routerConfig: router,
      // Stands in for the shell's material under the pages (`AppShell` is a
      // `Scaffold`), with a side menu.
      builder: (context, child) => Material(
        child: Row(
          children: [
            const SizedBox(width: 40),
            Expanded(child: child!),
          ],
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
  return router;
}

PageTransitionHarness _page(WidgetTester tester, Key key) =>
    ScreenHarness(tester).byKey(PageTransitionHarness.kind, key);

/// Halfway through a page coming in, and through one going back.
final _openHalf = DsDuration.pageOpen ~/ 2;
final _closeHalf = DsDuration.pageClose ~/ 2;

/// One frame of a 60 Hz screen.
const _frame = Duration(microseconds: 16667);

void main() {
  test('the theme of every variant slides pages on every platform', () {
    for (final variant in AppThemeVariant.values) {
      final builders = AppTheme.of(variant).pageTransitionsTheme.builders;
      for (final platform in TargetPlatform.values) {
        expect(
          builders[platform],
          isA<PageSlideTransitionsBuilder>(),
          reason: '$variant on $platform',
        );
      }
    }
    const builder = PageSlideTransitionsBuilder();
    // Short: every opening of a document waits for it.
    expect(builder.transitionDuration, const Duration(milliseconds: 280));
    expect(
      builder.reverseTransitionDuration,
      const Duration(milliseconds: 220),
    );
  });

  testWidgets('the page of an object starts gently and settles softly: no '
      'jump in the first frame, most of the way by the middle', (tester) async {
    final router = await _pumpPages(tester);
    final card = _page(tester, _card('1'));
    final width = _page(tester, _list).rect.width;

    unawaited(router.push('/list/1'));
    await tester.pump();
    await tester.pump(_frame);
    // One frame in: the page has come less than a twentieth of the way.
    final first = width - (card.backdropRect.left - 40);
    expect(first, inExclusiveRange(0, width / 20));

    await tester.pump(_openHalf - _frame);
    // The middle: the page has come most of the way and slows down.
    final half = width - (card.backdropRect.left - 40);
    expect(half / width, inExclusiveRange(0.8, 0.95));
    await tester.pumpAndSettle();
  });

  testWidgets('going back starts gently too: the page has left little after '
      'one frame (it goes in less time than it came)', (tester) async {
    final router = await _pumpPages(tester);
    final width = _page(tester, _list).rect.width;
    unawaited(router.push('/list/1'));
    await tester.pumpAndSettle();
    final card = _page(tester, _card('1'));

    router.pop();
    await tester.pump();
    await tester.pump(_frame);
    expect(card.backdropRect.left - 40, inExclusiveRange(0, width / 10));
    await tester.pumpAndSettle();
    expect(card.exists, isFalse);
  });

  testWidgets('the page of an object comes in opaque over the list: the list '
      'moves left under a scrim and is not seen through the page', (
    tester,
  ) async {
    final router = await _pumpPages(tester);
    final list = _page(tester, _list);
    final card = _page(tester, _card('1'));
    final width = list.rect.width;

    unawaited(router.push('/list/1'));
    await tester.pump();
    await tester.pump(_openHalf);

    // Midway: both pages are drawn, the card is on its way from the right.
    expect(card.onStage, isTrue);
    expect(list.onStage, isTrue);
    expect(card.durations, (DsDuration.pageOpen, DsDuration.pageClose));
    // Nothing above the card makes it see-through, and it stands on the page
    // colour from the first frame.
    expect(card.opacity, 1);
    expect(card.backdrop, AppTheme.of().scaffoldBackgroundColor);
    expect(card.backdrop!.a, 1);
    final at = card.backdropRect;
    expect(at.left, inExclusiveRange(list.rect.left, width));
    expect(at.width, closeTo(width, 0.5));
    // The card lies on top of the list wherever they overlap.
    expect(card.covers(list), isTrue);
    // The list moves left and darkens, but stays opaque itself.
    expect(list.rect.left, lessThan(0));
    expect(list.rect.left, greaterThan(-width * DsMotion.pageUnderShift));
    expect(list.shade, inExclusiveRange(0, DsMotion.pageUnderShade));
    expect(list.opacity, 1);
    // No gap between them: the right edge of the list is under the card.
    expect(list.rect.right, greaterThanOrEqualTo(at.left));

    await tester.pumpAndSettle();
    expect(card.rect.left, closeTo(40, 0.01));
    expect(card.shade, 0);
    // The list is offstage: none of it is drawn under the card.
    expect(list.onStage, isFalse);
  });

  testWidgets('the list under a card is not built anew when the card comes '
      'in and when it goes back: only its place and its scrim change', (
    tester,
  ) async {
    final router = await _pumpPages(tester);
    final before = _listBuilds;
    unawaited(router.push('/list/1'));
    await tester.pump();
    await tester.pump(_openHalf);
    // Midway the already built list is drawn, moved and darkened.
    expect(_page(tester, _list).rect.left, lessThan(40));
    await tester.pumpAndSettle();
    router.pop();
    await tester.pump();
    await tester.pump(_closeHalf);
    await tester.pumpAndSettle();
    expect(_page(tester, _list).rect.left, closeTo(40, 0.01));
    expect(_listBuilds - before, 0);
  });

  group('PageEntrance', () {
    testWidgets('a page of an object has come in at the end of its '
        'transition: not in the first frame of the push (offstage, its '
        'animation «complete» for the heroes), not midway', (tester) async {
      final router = await _pumpPages(tester);
      unawaited(router.push('/list/1'));
      await tester.pump();
      expect(_entered['Картка 1'], [false]);
      await tester.pump(_frame);
      await tester.pump(_openHalf);
      await tester.pump(DsDuration.pageOpen - _openHalf - _frame * 2);
      expect(_entered['Картка 1'], everyElement(isFalse));
      await tester.pumpAndSettle();
      expect(_entered['Картка 1']!.last, isTrue);
      // Built with it once: the content is not built twice at the end.
      expect(_entered['Картка 1']!.where((e) => e), hasLength(1));
      // The list under it (a section page, no transition) has come in.
      expect(_entered['Список']!.last, isTrue);
    });

    testWidgets('without the animations of the system the content is there '
        'in the first frame and is not built again at the end', (tester) async {
      tester.platformDispatcher.accessibilityFeaturesTestValue =
          const FakeAccessibilityFeatures(disableAnimations: true);
      addTearDown(
        tester.platformDispatcher.clearAccessibilityFeaturesTestValue,
      );
      final router = await _pumpPages(tester);
      unawaited(router.push('/list/1'));
      await tester.pump();
      expect(_entered['Картка 1'], [true]);
      await tester.pump(_frame);
      final builds = _entered['Картка 1']!.length;
      await tester.pumpAndSettle();
      expect(_entered['Картка 1'], everyElement(isTrue));
      expect(_entered['Картка 1'], hasLength(builds));
    });

    testWidgets('a page sent back midway never comes in, and nothing is '
        'built after it is gone', (tester) async {
      final router = await _pumpPages(tester);
      unawaited(router.push('/list/1'));
      await tester.pump();
      await tester.pump(_openHalf);
      router.pop();
      await tester.pumpAndSettle();
      expect(_page(tester, _card('1')).exists, isFalse);
      expect(_entered['Картка 1'], everyElement(isFalse));
      expect(tester.takeException(), isNull);
      // Opened again, the card comes in as it did the first time.
      unawaited(router.push('/list/1'));
      await tester.pumpAndSettle();
      expect(_entered['Картка 1']!.last, isTrue);
    });

    testWidgets('a page built by its address and a new object at its own '
        'address after the first save do not wait for a transition', (
      tester,
    ) async {
      final router = await _pumpPages(tester, initial: '/list/1');
      await tester.pump();
      expect(_entered['Картка 1']!.last, isTrue);

      unawaited(router.push('/list/new'));
      await tester.pumpAndSettle();
      unawaited(router.replace('/list/7'));
      await tester.pump();
      await tester.pump();
      expect(_entered['Картка 7']!.last, isTrue);
    });
  });

  testWidgets('a new widget of a section page under a page of an object '
      'waits until the page above goes back', (tester) async {
    var card = false;
    late StateSetter update;
    // The navigator's pages get a new list widget on every build, as the router
    // does for every page of the app on each address change.
    await tester.pumpWidget(
      MaterialApp(
        theme: AppTheme.of(),
        home: StatefulBuilder(
          builder: (context, setState) {
            update = setState;
            return Navigator(
              pages: [
                MenuPage(
                  key: const ValueKey('list-page'),
                  child: _Page('Список', key: _list),
                ),
                if (card)
                  MaterialPage<void>(
                    key: const ValueKey('card-page'),
                    child: _Page('Картка 1', key: _card('1')),
                  ),
              ],
              onDidRemovePage: (_) => update(() => card = false),
            );
          },
        ),
      ),
    );
    final before = _listBuilds;
    update(() => card = true);
    await tester.pumpAndSettle();
    // The new widget of the list waits under the card.
    expect(_listBuilds - before, 0);
    update(() {});
    await tester.pumpAndSettle();
    expect(_listBuilds - before, 0);
    update(() => card = false);
    await tester.pump();
    // When the card goes back, the list is built once, with its newest widget.
    expect(_listBuilds - before, 1);
    await tester.pumpAndSettle();
    expect(_listBuilds - before, 1);
    expect(_page(tester, _list).rect.left, closeTo(0, 0.01));
  });

  testWidgets('going back is the mirror: the card leaves to the right, the '
      'list comes back from the left and lightens', (tester) async {
    final router = await _pumpPages(tester);
    unawaited(router.push('/list/1'));
    await tester.pumpAndSettle();
    final list = _page(tester, _list);
    final card = _page(tester, _card('1'));

    router.pop();
    await tester.pump();
    await tester.pump(_closeHalf);

    expect(card.onStage, isTrue);
    expect(list.onStage, isTrue);
    expect(card.opacity, 1);
    final at = card.backdropRect;
    expect(at.left, greaterThan(40));
    expect(list.rect.left, lessThan(40));
    expect(list.shade, inExclusiveRange(0, DsMotion.pageUnderShade));
    expect(list.rect.right, greaterThanOrEqualTo(at.left));

    await tester.pumpAndSettle();
    expect(card.exists, isFalse);
    expect(list.rect.left, closeTo(40, 0.01));
    expect(list.shade, 0);
  });

  testWidgets('a card opened from a card moves the first card the same way', (
    tester,
  ) async {
    final router = await _pumpPages(tester);
    unawaited(router.push('/list/1'));
    await tester.pumpAndSettle();
    unawaited(router.push('/list/2'));
    await tester.pump();
    await tester.pump(_openHalf);

    final first = _page(tester, _card('1'));
    final second = _page(tester, _card('2'));
    expect(second.opacity, 1);
    expect(second.covers(first), isTrue);
    expect(first.rect.left, lessThan(40));
    expect(first.shade, greaterThan(0));

    await tester.pumpAndSettle();
    expect(first.onStage, isFalse);
    expect(second.rect.left, closeTo(40, 0.01));
  });

  testWidgets('a new object at its own address after the first save does not '
      'slide in again', (tester) async {
    final router = await _pumpPages(tester);
    unawaited(router.push('/list/new'));
    await tester.pumpAndSettle();
    // As the form of a new document and the card of a new item do.
    unawaited(router.replace('/list/7'));
    await tester.pump();
    await tester.pump();

    final saved = _page(tester, _card('7'));
    expect(saved.rect.left, closeTo(40, 0.01));
    expect(_page(tester, _card('new')).exists, isFalse);
    expect(_page(tester, _list).onStage, isFalse);
  });

  testWidgets('a section of the menu comes at once', (tester) async {
    final router = await _pumpPages(tester);
    router.go('/other');
    await tester.pump();
    await tester.pump();

    final section = _page(tester, _section);
    expect(section.rect.left, closeTo(40, 0.01));
    expect(section.shade, 0);
    expect(_page(tester, _list).exists, isFalse);
  });

  testWidgets('without the animations of the system a page is in place at '
      'once and gone at once', (tester) async {
    tester.platformDispatcher.accessibilityFeaturesTestValue =
        const FakeAccessibilityFeatures(disableAnimations: true);
    addTearDown(tester.platformDispatcher.clearAccessibilityFeaturesTestValue);
    final router = await _pumpPages(tester);
    final list = _page(tester, _list);
    final card = _page(tester, _card('1'));

    unawaited(router.push('/list/1'));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 1));
    expect(card.backdropRect.left, closeTo(40, 0.01));
    expect(card.covers(list), isTrue);
    expect(list.rect.left, closeTo(40, 0.01));
    expect(list.shade, 0);

    await tester.pumpAndSettle();
    router.pop();
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 1));
    // The card is still on its way out for the navigator, but out of
    // sight already; the list is back in its place, not darkened.
    expect(card.backdropRect.left, greaterThanOrEqualTo(list.rect.right));
    expect(list.rect.left, closeTo(40, 0.01));
    expect(list.shade, 0);
  });

  testWidgets('the program after the sign-in comes at once, without motion', (
    tester,
  ) async {
    final app = await pumpApp(tester, withAuth(standardRpc()));
    expect(app.location, startsWith('/login'));
    HarnessSettle.oneFrame();
    await app.login.logIn(olegId, 'secret1');
    await tester.pump(_openHalf);
    final shell = PageTransitionHarness.of(app.shell);
    expect(shell.onStage, isTrue);
    expect(shell.rect.left, 0);
    expect(shell.opacity, 1);
    await tester.pumpAndSettle();
    HarnessSettle.reset();
    expect(app.location, '/');
  });

  group('the app on a phone', () {
    testWidgets('«Створити» in a journal: the new document covers the '
        'journal from the first frame, the journal goes off the stage', (
      tester,
    ) async {
      final rpc = proofRpc()
        ..on('doc.list', (p) => {'items': <Object?>[], 'total': 0});
      final app = await pumpApp(
        tester,
        rpc,
        location: AppRoutes.documentJournal(type: tastingType),
        window: WindowSize.phone,
      );
      final journal = PageTransitionHarness.of(app.journal);

      HarnessSettle.oneFrame();
      await app.journal.create();
      await tester.pump(_openHalf);
      final form = PageTransitionHarness.of(app.documentForm);
      expect(app.location, contains('/new/$tastingType'));
      expect(form.opacity, 1);
      expect(form.backdrop!.a, 1);
      expect(form.covers(journal), isTrue);
      expect(journal.shade, greaterThan(0));

      await tester.pumpAndSettle();
      HarnessSettle.reset();
      expect(journal.onStage, isFalse);
      expect(form.shade, 0);

      // «Назад» (Esc in the form) brings the journal back from under it.
      HarnessSettle.oneFrame();
      await app.documentForm.close();
      await tester.pump(_closeHalf);
      expect(journal.onStage, isTrue);
      expect(form.opacity, 1);
      expect(journal.rect.right, greaterThanOrEqualTo(form.backdropRect.left));
      await tester.pumpAndSettle();
      HarnessSettle.reset();
      expect(app.location, isNot(contains('/new/')));
      expect(journal.shade, 0);
    });

    testWidgets('a card of a catalog opened from its list slides in the same '
        'way', (tester) async {
      final app = await pumpApp(
        tester,
        proofRpc(),
        location: AppRoutes.catalog(varietyType),
        window: WindowSize.phone,
      );
      final list = PageTransitionHarness.of(app.catalogList);

      HarnessSettle.oneFrame();
      await app.catalogList.open('Мерло');
      await tester.pump(_openHalf);
      final card = PageTransitionHarness.of(app.catalogItem);
      expect(card.opacity, 1);
      expect(card.covers(list), isTrue);
      expect(list.shade, greaterThan(0));

      await tester.pumpAndSettle();
      HarnessSettle.reset();
      expect(list.onStage, isFalse);
    });
  });
}
