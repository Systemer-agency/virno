import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/actions/action_buttons/action_buttons.dart';
import 'package:oblik/core/ui/actions/action_host/action_host.dart';
import 'package:oblik/core/ui/actions/app_action.dart';
import 'package:oblik/core/ui/actions/app_commands.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/core/ui/input_mode/input_mode.dart';
import 'package:oblik/core/ui/page_frame/page_frame.dart';

import '../../../harness_core/harness.dart';
import '../ds/gallery_harness.dart';

Future<void> _pump(
  WidgetTester tester,
  Widget child, {
  Size size = const Size(1280, 700),
}) {
  tester.view.physicalSize = size;
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  return tester.pumpWidget(
    MaterialApp(
      theme: AppTheme.of(),
      builder: (context, child) => InputModeScope(child: child!),
      home: Scaffold(body: child),
    ),
  );
}

void main() {
  group('BusyBar', () {
    testWidgets('PageFrame: busy, toolbar and the page gutter', (tester) async {
      Widget page({required bool busy}) => PageFrame(
        title: 'Журнал',
        busy: busy,
        toolbar: const SizedBox(height: 32, key: Key('toolbar')),
        padded: true,
        child: const SizedBox.expand(key: Key('body')),
      );
      final screen = ScreenHarness(tester);
      await _pump(tester, page(busy: false));
      // The body comes in (DsEnter); its place is where it settles.
      await tester.pumpAndSettle();
      final body = screen.box(const Key('body')).rect.topLeft;
      final toolbar = screen.box(const Key('toolbar')).rect;
      expect(body.dx, DsPage.gutter);
      expect(toolbar.left, DsPage.gutter);
      expect(body.dy, toolbar.bottom + DsPage.toolbar.bottom + DsPage.body.top);

      await _pump(tester, page(busy: true));
      expect(screen.count(BusyBarHarness.kind), 1);
      expect(screen.countOfType<LinearProgressIndicator>(), 1);
      expect(screen.box(const Key('body')).rect.topLeft, body);

      // There is no busy line at all when the page has nothing to wait for.
      await _pump(
        tester,
        const PageFrame(title: 'Звіт', child: SizedBox.expand()),
      );
      expect(screen.count(BusyBarHarness.kind), 0);
    });
  });

  group('copying the title', () {
    Future<PageFrameHarness> pumpCopyable(
      WidgetTester tester, {
      bool dirty = false,
      String? subtitleCopyLabel,
      String subtitle = 'РН-000029 від 20.11.2026',
    }) async {
      tester.view.physicalSize = const Size(1440, 900);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      await tester.pumpWidget(
        MaterialApp(
          theme: AppTheme.of(),
          home: InputModeScope(
            child: Scaffold(
              body: PageFrame(
                title: 'Реалізація товарів і послуг',
                dirty: dirty,
                subtitle: subtitle,
                subtitleCopyLabel: subtitleCopyLabel,
                child: const SizedBox.expand(),
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      return ScreenHarness(tester).first(PageFrameHarness.kind);
    }

    testWidgets('the right button on the title: «Копіювати назву» copies '
        'the name without the « *» of unsaved changes', (tester) async {
      final clipboard = ClipboardCapture(tester);
      final frame = await pumpCopyable(tester, dirty: true);
      expect(frame.title, 'Реалізація товарів і послуг *');
      expect(frame.titleToCopy, 'Реалізація товарів і послуг');
      final menu = await frame.rightClickTitle();
      expect(menu.labels, [
        'Копіювати назву',
        'Копіювати «РН-000029 від 20.11.2026»',
      ]);
      await menu.choose(const Key(PageFrame.copyTitleId));
      expect(clipboard.copied, ['Реалізація товарів і послуг']);
      expect(
        frame.screen.snack.message,
        'Скопійовано: Реалізація товарів і послуг',
      );
    });

    testWidgets('the right button on the subtitle: the same menu; the page '
        'names the entry of its subtitle', (tester) async {
      final clipboard = ClipboardCapture(tester);
      final frame = await pumpCopyable(
        tester,
        subtitleCopyLabel: 'Копіювати номер і дату',
      );
      final menu = await frame.rightClickSubtitle();
      expect(menu.labels, ['Копіювати назву', 'Копіювати номер і дату']);
      await menu.choose(const Key(PageFrame.copySubtitleId));
      expect(clipboard.copied, ['РН-000029 від 20.11.2026']);
    });

    testWidgets('the mouse over a line brings nothing: no copy button, the '
        'text does not move (less under the mouse)', (tester) async {
      final frame = await pumpCopyable(tester, dirty: true);
      final before = frame.titleText.rect;
      final buttons = frame.buttonCount;
      await frame.hoverTitle();
      expect(frame.buttonCount, buttons);
      expect(frame.titleText.rect, before);
      await frame.hoverSubtitle();
      expect(frame.buttonCount, buttons);
    });

    testWidgets('a title that fills its line takes the whole of it', (
      tester,
    ) async {
      final long = List.filled(12, 'Оборотно-сальдова відомість').join(' ');
      tester.view.physicalSize = const Size(1440, 900);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      await tester.pumpWidget(
        MaterialApp(
          theme: AppTheme.of(),
          home: Scaffold(
            body: PageFrame(title: long, child: const SizedBox.expand()),
          ),
        ),
      );
      await tester.pumpAndSettle();
      final frame = ScreenHarness(tester).first(PageFrameHarness.kind);
      final title = frame.titleText.rect;
      // The title takes the whole line of the bar (less its padding).
      expect(title.right, closeTo(1440 - DsPage.titleBarPadding.right, 1));
      await frame.hoverTitle();
      expect(frame.titleText.rect, title);
    });

    testWidgets('the right button on the title: the menu at the press, '
        'with Ctrl on a Mac too', (tester) async {
      final frame = await pumpCopyable(tester);
      late List<String> atPress;
      final menu = MenuHarness(tester);
      await frame.titleText.rightPress(() async => atPress = menu.labels);
      expect(atPress, [
        'Копіювати назву',
        'Копіювати «РН-000029 від 20.11.2026»',
      ]);
      await frame.titleText.press(LogicalKeyboardKey.escape);
      expect(menu.isOpen, isFalse);
      debugDefaultTargetPlatformOverride = TargetPlatform.macOS;
      try {
        await frame.titleText.ctrlClick();
        expect(menu.isOpen, isTrue);
      } finally {
        debugDefaultTargetPlatformOverride = null;
      }
    });

    testWidgets('a long subtitle is quoted cut in the label of its entry', (
      tester,
    ) async {
      final long =
          'За період з 01.01.2026 по 31.12.2026, організація ТОВ '
          '«Приклад Трейд», рахунки 361, 631';
      final frame = await pumpCopyable(tester, subtitle: long);
      final menu = await frame.rightClickTitle();
      final label = menu.labels.last;
      expect(label, startsWith('Копіювати «За період з 01.01.2026'));
      expect(label, endsWith('…»'));
      expect(label.length, 'Копіювати «»'.length + PageFrame.copyLabelLength);
    });

    testWidgets('a finger: a long press on the title opens the same menu', (
      tester,
    ) async {
      final clipboard = ClipboardCapture(tester);
      final frame = await pumpCopyable(tester);
      final menu = await frame.holdTitle();
      expect(menu.labels.first, 'Копіювати назву');
      await menu.choose(const Key(PageFrame.copyTitleId));
      expect(clipboard.copied, ['Реалізація товарів і послуг']);
    });

    testWidgets('a finger holds a title cut on a phone: the menu opens, the '
        'tooltip of the cut text does not take the long press', (tester) async {
      final long = List.filled(6, 'Оборотно-сальдова відомість').join(' ');
      tester.view.physicalSize = WindowSize.phone;
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      await tester.pumpWidget(
        MaterialApp(
          theme: AppTheme.of(),
          home: InputModeScope(
            child: Scaffold(
              body: PageFrame(title: long, child: const SizedBox.expand()),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      final frame = ScreenHarness(tester).first(PageFrameHarness.kind);
      expect(frame.hasTooltip(long), isTrue);
      final menu = await frame.holdTitle();
      expect(menu.labels, ['Копіювати назву']);
    });

    testWidgets('a subtitle that is no text to copy has no entry (the '
        'number of a new document)', (tester) async {
      tester.view.physicalSize = const Size(1440, 900);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      await tester.pumpWidget(
        MaterialApp(
          theme: AppTheme.of(),
          home: InputModeScope(
            child: Scaffold(
              body: PageFrame(
                title: 'Реалізація товарів і послуг',
                subtitle: '(новий) від 20.11.2026',
                copySubtitle: false,
                child: const SizedBox.expand(),
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      final frame = ScreenHarness(tester).first(PageFrameHarness.kind);
      expect(frame.subtitle, '(новий) від 20.11.2026');
      final menu = await frame.rightClickTitle();
      expect(menu.labels, ['Копіювати назву']);
    });
  });

  group('title bar', () {
    PageFrame page(int buttons) => PageFrame(
      title: 'Надходження товарів і послуг',
      subtitle: 'НТ-000025 від 06.12.2025',
      actions: [
        for (var i = 0; i < buttons; i++)
          OutlinedButton(onPressed: () {}, child: Text('Команда $i (Ctrl+$i)')),
      ],
      child: const SizedBox.expand(),
    );

    testWidgets('actions that fit stand beside the title', (tester) async {
      await _pump(tester, page(2));
      final frame = ScreenHarness(tester).first(PageFrameHarness.kind);
      final title = frame.titleText.rect;
      final bar = frame.actionBar.rect;
      expect(bar.left, greaterThanOrEqualTo(title.right));
      expect(bar.top, lessThan(title.bottom));
      expect(bar.right, closeTo(1280 - DsPage.titleBarPadding.right, 0.5));
    });

    // «Звіт про використання доходів…» must not be cut off with «…» beside the
    // buttons of the report at 1240 px.
    testWidgets('a long title beside the actions wraps to two smaller '
        'lines, not cut', (tester) async {
      const long =
          'Аналіз продажу за контрагентами, договорами, номенклатурою й '
          'менеджерами за період';
      Future<PageFrameHarness> pump(String title) async {
        await _pump(
          tester,
          PageFrame(
            title: title,
            // The test font is twice as wide as the app's.
            actions: const [SizedBox(width: 400, height: DsSize.control)],
            child: const SizedBox.expand(),
          ),
          size: const Size(1240, 700),
        );
        return ScreenHarness(tester).first(PageFrameHarness.kind);
      }

      final short = await pump('Аналіз продажу');
      expect(short.titleLines, 1);
      final frame = await pump(long);
      expect(frame.titleIsCut, isFalse);
      expect(frame.titleLines, 2);
      final bar = frame.actionBar.rect;
      expect(bar.left, greaterThanOrEqualTo(frame.titleText.rect.right));
      expect(bar.top, lessThan(frame.titleText.rect.bottom));
    });

    testWidgets('actions that leave the title too little go to a line of '
        'their own', (tester) async {
      await _pump(tester, page(6), size: const Size(800, 700));
      final frame = ScreenHarness(tester).first(PageFrameHarness.kind);
      final title = frame.titleText.rect;
      final bar = frame.actionBar.rect;
      expect(tester.takeException(), isNull);
      // The title keeps its line, readable.
      expect(title.width, greaterThan(PageFrame.titleMinWidth / 2));
      expect(bar.top, greaterThanOrEqualTo(title.bottom));
      // From the edge of the page, where its title and its fields start.
      expect(bar.left, closeTo(DsPage.titleBarPadding.left, 0.5));
    });
  });

  testWidgets('a short title keeps its line beside two icons on a phone of '
      '360 px', (tester) async {
    // «Продаж» with «ⓘ» and «?» must not wrap to two lines: the title must not
    // keep 240 px it does not need.
    await _pump(
      tester,
      PageFrame(
        title: 'Продаж',
        // «ⓘ» and «?» under a finger: squares of DsSize.touchTarget
        actions: [
          for (final icon in [DsIcons.info, DsIcons.help])
            SizedBox.square(
              dimension: DsSize.touchTarget,
              child: IconButton(icon: Icon(icon), onPressed: () {}),
            ),
        ],
        child: const SizedBox.expand(),
      ),
      size: const Size(360, 800),
    );
    final frame = ScreenHarness(tester).first(PageFrameHarness.kind);
    final title = frame.titleText.rect;
    final bar = frame.actionBar.rect;
    expect(bar.left, greaterThanOrEqualTo(title.right));
    expect(bar.top, lessThan(title.bottom));
  });

  testWidgets('a short title keeps its least width on the desktop: the '
      'actions that leave less go under it, as before', (tester) async {
    // The desktop keeps its header: measuring the title as on a phone would put
    // the actions of the journal beside «Реалізації товарів і послуг» in one
    // theme and under it in the others (golden «Вечірня»).
    const window = Size(1280, 700);
    const title = 'Продаж';
    // Actions that leave the title more than its own width but less than
    // titleMinWidth.
    final actionsWidth =
        window.width -
        DsPage.titleBarPadding.horizontal -
        PageFrame.titleMinWidth +
        DsSpace.xl;
    await _pump(
      tester,
      PageFrame(
        title: title,
        actions: [SizedBox(width: actionsWidth, height: DsSize.control)],
        child: const SizedBox.expand(),
      ),
      size: window,
    );
    final frame = ScreenHarness(tester).first(PageFrameHarness.kind);
    final text = frame.titleText.rect;
    final bar = frame.actionBar.rect;
    expect(text.width, lessThan(PageFrame.titleMinWidth - DsSpace.xl));
    expect(bar.top, greaterThanOrEqualTo(text.bottom));
  });

  // A long description under the title (a module page of «Опис API» names its
  // seven modules) must not be cut to one line on a phone. In a phone window it
  // wraps; on wider screens it keeps one line, shown in full on hover.
  group('the subtitle', () {
    const long =
        'Дегустації, погріб і витримка, розлив, етикетки, склад тари, '
        'партії вина і звіти комісії: сім модулів, що спираються на цей';
    Widget page() => PageFrame(
      title: 'Модуль виноробства',
      subtitle: long,
      actions: [OutlinedButton(onPressed: () {}, child: const Text('Дія'))],
      child: const SizedBox.expand(),
    );

    for (final (name, window) in [
      ('a phone', WindowSize.phone),
      ('a phone held landscape', WindowSize.phoneLandscape),
    ]) {
      testWidgets('$name: a long subtitle wraps, nothing is cut', (
        tester,
      ) async {
        await _pump(tester, page(), size: window);
        final frame = ScreenHarness(tester).first(PageFrameHarness.kind);
        expect(tester.takeException(), isNull);
        expect(frame.subtitleIsCut, isFalse);
        expect(frame.subtitleLines, greaterThan(1));
      });
    }

    for (final window in [WindowSize.tablet, const Size(1280, 700)]) {
      testWidgets('${window.width.toInt()} px: the subtitle keeps one line', (
        tester,
      ) async {
        await _pump(tester, page(), size: window);
        final frame = ScreenHarness(tester).first(PageFrameHarness.kind);
        expect(frame.subtitleLines, 1);
      });
    }
  });

  // In a phone window a page's buttons stay on one line: the main ones remain
  // and the rest go into «⋮». This is generic: the actions are the host's, and
  // an action of a module (here `test_mod.fill`, no type of the program) folds
  // like the others.
  group('the window of a phone', () {
    late List<String> ran;
    Widget page() {
      AppAction action(
        String id,
        String label, {
        SingleActivator? key,
        bool primary = false,
        bool enabled = true,
      }) => AppAction(
        id: id,
        label: label,
        shortcut: key,
        primary: primary,
        enabled: enabled,
        disabledReason: enabled ? null : 'Документ не записано',
        run: () async {
          ran.add(id);
          return null;
        },
      );
      return ActionHost(
        actions: [
          action('post', 'Провести', key: AppCommands.submit),
          action('unpost', 'Скасувати проведення'),
          action('create', 'Створити', key: AppCommands.create, primary: true),
          action('test_mod.fill', 'Дія модуля'),
          action('copy', 'Скопіювати', key: AppCommands.copy, enabled: false),
        ],
        child: PageFrame(
          title: 'Журнал документів',
          actions: [
            const ActionButtons(only: ['post', 'unpost']),
            OutlinedButton(onPressed: () {}, child: const Text('Друк')),
            const ActionButtons(only: ['create', 'test_mod.fill', 'copy']),
          ],
          child: const SizedBox.expand(),
        ),
      );
    }

    setUp(() => ran = []);

    testWidgets('the main buttons stay in one line, the rest go into «⋮»; '
        'an entry runs its action, an unavailable one is disabled', (
      tester,
    ) async {
      await _pump(tester, page(), size: WindowSize.phone);
      final frame = ScreenHarness(tester).first(PageFrameHarness.kind);
      expect(frame.actionLines, 1);
      expect(frame.actionLabels, ['Інші дії', 'Друк', 'Створити (Ins)']);
      await frame.openMoreActions();
      final menu = frame.actionMenu;
      expect(menu.ids, ['post', 'unpost', 'test_mod.fill', 'copy']);
      expect(menu.labelOf('post'), 'Провести (Ctrl+Enter)');
      expect(menu.labelOf('test_mod.fill'), 'Дія модуля');
      expect(menu.canRun('copy'), isFalse);
      expect(menu.reasonOf('copy'), 'Документ не записано');
      await menu.choose('test_mod.fill');
      expect(ran, ['test_mod.fill']);
      await frame.openMoreActions();
      await frame.actionMenu.choose('post');
      expect(ran, ['test_mod.fill', 'post']);
    });

    testWidgets('a single action to fold stays a button', (tester) async {
      await _pump(
        tester,
        ActionHost(
          actions: [
            AppAction(id: 'refresh', label: 'Оновити', run: () async => null),
          ],
          child: const PageFrame(
            title: 'Робочий стіл',
            actions: [ActionButtons()],
            child: SizedBox.expand(),
          ),
        ),
        size: WindowSize.phone,
      );
      final frame = ScreenHarness(tester).first(PageFrameHarness.kind);
      expect(frame.moreActions, isNotShown);
      expect(frame.actionLabels, ['Оновити']);
    });

    testWidgets('a finger: the entries without their keys', (tester) async {
      await _pump(tester, page(), size: WindowSize.phone);
      final frame = ScreenHarness(tester).first(PageFrameHarness.kind);
      final menu = await frame.touchMoreActions();
      expect(menu.labels.first, 'Провести');
      expect(frame.actionLabels.last, 'Створити');
    });

    testWidgets('a phone held landscape folds too; a tablet and the desktop '
        'keep every button', (tester) async {
      await _pump(tester, page(), size: WindowSize.phoneLandscape);
      final frame = ScreenHarness(tester).first(PageFrameHarness.kind);
      expect(frame.moreActions, isShown);

      for (final size in [WindowSize.tablet, const Size(1280, 700)]) {
        await _pump(tester, page(), size: size);
        expect(frame.moreActions, isNotShown, reason: '$size');
        expect(frame.actionLabels, [
          'Провести (Ctrl+Enter)',
          'Скасувати проведення',
          'Друк',
          'Створити (Ins)',
          'Дія модуля',
          'Скопіювати (F9)',
        ], reason: '$size');
      }
    });
  });

  // A page shows a spinner, then its data in a table that takes the keyboard.
  // The focus of the table (and the scroll of the list) must not merge into the
  // node `page:<route>`: otherwise its role changes in the browser, and the web
  // engine makes a new element without the identifier (so `page:/api-docs` in
  // «Опис API» «є не завжди», and the same goes for every page).
  testWidgets('the node page:<route> keeps its shape when the data comes: '
      'the scroll of the content does not merge into it', (tester) async {
    final loaded = ValueNotifier(false);
    addTearDown(loaded.dispose);
    final router = GoRouter(
      initialLocation: '/journal',
      routes: [
        GoRoute(
          path: '/journal',
          builder: (context, _) => Scaffold(
            body: PageFrame(
              title: 'Журнал',
              child: ValueListenableBuilder<bool>(
                valueListenable: loaded,
                builder: (context, data, _) => data
                    // A table that takes the keyboard (with its own focus node,
                    // as `DenseTable` has) over a long list.
                    ? Focus(
                        child: ListView(
                          children: [
                            for (var i = 0; i < 100; i++) Text('Рядок $i'),
                          ],
                        ),
                      )
                    : const Center(child: Text('Завантаження')),
              ),
            ),
          ),
        ),
      ],
    );
    addTearDown(router.dispose);
    tester.view.physicalSize = const Size(1280, 700);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      MaterialApp.router(theme: AppTheme.of(), routerConfig: router),
    );
    await tester.pumpAndSettle();
    final screen = ScreenHarness(tester);
    const id = 'page:/journal';
    final before = screen.semanticsShapeOf(id);
    loaded.value = true;
    await tester.pumpAndSettle();
    expect(screen.semanticsShapeOf(id), before);
  });

  // «Період: …» of «Фінансова звітність», a `PopupMenuButton` with a child, is
  // no semantics container, so it would merge into the node `page:/statements`,
  // and the whole page would become the button (a button by its role in the
  // browser and for a screen reader, its rect the whole page, its text the
  // title and the label of the button). A lone such button merges; two of them
  // conflict and stay apart, so each slot is checked alone. The actions and the
  // toolbar keep their own nodes.
  for (final slot in ['actions', 'toolbar']) {
    testWidgets('a lone button of the $slot that is no semantics container '
        'does not merge into the node page:<route>', (tester) async {
      final button = PopupMenuButton<int>(
        tooltip: 'Звітний період',
        itemBuilder: (_) => const [
          PopupMenuItem(value: 1, child: Text('Півріччя')),
        ],
        child: const Text('Період: 2026 рік'),
      );
      final router = GoRouter(
        initialLocation: '/journal',
        routes: [
          GoRoute(
            path: '/journal',
            builder: (context, _) => Scaffold(
              body: PageFrame(
                title: 'Журнал',
                subtitle: '2026 рік',
                actions: [if (slot == 'actions') button],
                toolbar: slot == 'toolbar' ? button : null,
                child: const SizedBox.expand(),
              ),
            ),
          ),
        ],
      );
      addTearDown(router.dispose);
      tester.view.physicalSize = const Size(1280, 700);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      await tester.pumpWidget(
        MaterialApp.router(theme: AppTheme.of(), routerConfig: router),
      );
      await tester.pumpAndSettle();
      final screen = ScreenHarness(tester);
      const id = 'page:/journal';
      // The page node is the page: its title, not a button.
      expect(screen.semanticsIsButton(id), isFalse);
      expect(screen.semanticsTextOf(id), 'Журнал\n2026 рік');
      expect(screen.semanticsShapeOf(id), isNot(contains('tap')));
    });
  }
}
