// The modules' additions to the shell slots are checked at startup
// (`ShellContributions.of`, called by `startOverrides`): a key the program
// takes, a key claimed by two additions, a broken id or an action of a dock
// that no module adds stops the start with a StateError instead of silently
// letting one of them win. The module strips above the top bar (`shell.banner`)
// appear in their order, with their own ids. The steps before leaving
// (`shell.leave`) are awaited, in order, before the session ends.
import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/bootstrap.dart';
import 'package:oblik/core/modules/active_modules.dart';
import 'package:oblik/core/modules/client_module.dart';
import 'package:oblik/core/modules/slot.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/features/auth/auth_controller.dart';
import 'package:oblik/modules.dart';
import 'package:oblik/shell/app_shell/shell_keys.dart';
import 'package:oblik/shell/app_shell/shell_slots.dart';

import '../../harness_core/harness.dart';
import '../../support/fixtures.dart';
import '../../support/fixtures_auth.dart';
import '../../support/test_app.dart';
import '../../support/test_panel_module.dart';

ShellDock _dock(String id, SingleActivator key) => ShellDock(
  id: id,
  label: 'Тестова панель $id',
  activator: key,
  build: (_) => const SizedBox.shrink(),
);

ShellContributions _of(List<Contribution> contributes) => ShellContributions.of(
  ActiveModules([
    ...clientModules,
    ClientModule(
      'test_panel',
      label: 'Тестова панель',
      contributes: contributes,
    ),
  ]),
);

const _ctrlShift = SingleActivator(
  LogicalKeyboardKey.keyL,
  control: true,
  shift: true,
);

void main() {
  testWidgets('«Вийти» waits for the steps of the modules (shell.leave), in '
      'their order, before the session ends', (tester) async {
    final steps = <String>[];
    final held = Completer<void>();
    final rpc = withAuth(standardRpc(), signedIn: olegId);
    final app = await pumpApp(
      tester,
      rpc,
      modules: [
        ...clientModules,
        ClientModule(
          'test_leave',
          label: 'Тестовий вихід',
          contributes: [
            shellLeave.add(
              ShellLeave(
                id: 'first',
                before: (_, _) async {
                  steps.add('first');
                  await held.future;
                },
              ),
            ),
            shellLeave.add(
              ShellLeave(
                id: 'second',
                before: (_, _) async => steps.add('second'),
              ),
            ),
          ],
        ),
      ],
      store: {
        'session.period': '2026-03',
        AuthStoreKeys.lastBase(testServer): baseId,
        AuthStoreKeys.token(testServer, baseId): '$baseId.secret-$olegId',
      },
      pinnedMenu: true,
    );
    final menu = await app.screen.userChip.openMenu();
    await menu.choose(const Key('user-chip-logout'));
    await app.screen.pump();
    expect(steps, ['first']);
    expect(rpc.count('auth.logout'), 0);
    held.complete();
    await app.screen.settle();
    expect(steps, ['first', 'second']);
    expect(rpc.count('auth.logout'), 1);
  });

  test('the docks and the actions come in the order of the modules', () {
    final shell = ShellContributions.of(ActiveModules(withTestPanel()));
    expect([for (final d in shell.docks) d.id], ['test_panel']);
    expect([for (final a in shell.actions) a.id], ['test_panel']);
    expect(shell.actions.single.tooltip, 'Тестова панель');
    expect(shell.actions.single.shownKey, same(testPanelKey));
  });

  test('the strips of the modules come in their order; a broken or a '
      'repeated id stops the start', () {
    ShellBanner strip(String id) =>
        ShellBanner(id: id, build: (_) => const SizedBox.shrink());
    final shell = _of([
      shellBanner.add(strip('first')),
      shellBanner.add(strip('second')),
    ]);
    expect([for (final b in shell.banners) b.id], ['first', 'second']);
    expect(
      () => _of([shellBanner.add(strip('Bad-Id'))]),
      throwsA(isA<StateError>()),
    );
    expect(
      () => _of([shellBanner.add(strip('a')), shellBanner.add(strip('a'))]),
      throwsA(isA<StateError>()),
    );
  });

  test('the corners keep their order; a bad id or two with one id stop the '
      'start', () {
    ShellCorner corner(String id) =>
        ShellCorner(id: id, build: (_) => const SizedBox.shrink());
    final shell = _of([
      shellCorner.add(corner('first')),
      shellCorner.add(corner('second')),
    ]);
    expect(
      [for (final c in shell.corners) c.id],
      [for (final c in _of([]).corners) c.id, 'first', 'second'],
    );
    for (final bad in [
      ['Bad-Id'],
      ['a', 'a'],
    ]) {
      expect(
        () => _of([for (final id in bad) shellCorner.add(corner(id))]),
        throwsA(isA<StateError>()),
      );
    }
  });

  group('a key the program or the browser takes', () {
    for (final (name, key) in [
      ('Ctrl+Shift+D — the postings panel', _key(LogicalKeyboardKey.keyD)),
      (
        'Ctrl+Shift+B — «Повідомити про проблему»',
        _key(LogicalKeyboardKey.keyB),
      ),
      (
        'Ctrl+Shift+E — «Налаштувати…» of a report',
        _key(LogicalKeyboardKey.keyE),
      ),
      ('Ctrl+Shift+T — the browser', _key(LogicalKeyboardKey.keyT)),
      (
        'Ctrl+Shift+← — a selection in a text field',
        _key(LogicalKeyboardKey.arrowLeft),
      ),
      (
        'Ctrl+Shift+U — a character by its code (IBus, Linux)',
        _key(LogicalKeyboardKey.keyU),
      ),
      (
        'Ctrl+Shift+Y — the downloads of Firefox, the collections of Edge',
        _key(LogicalKeyboardKey.keyY),
      ),
      (
        'Ctrl+Shift+Esc — the task manager of Windows',
        _key(LogicalKeyboardKey.escape),
      ),
    ]) {
      test('$name: the start fails', () {
        expect(
          () => _of([shellDock.add(_dock('test_panel', key))]),
          throwsA(
            isA<StateError>().having(
              (e) => e.message,
              'message',
              contains('taken by the program'),
            ),
          ),
        );
      });
    }
  });

  test('a key other than Ctrl+Shift+… is refused: Ctrl+Alt is AltGr on '
      'Windows («ґ» of the Ukrainian layout)', () {
    for (final key in const [
      SingleActivator(LogicalKeyboardKey.keyL, alt: true),
      SingleActivator(LogicalKeyboardKey.keyL, control: true),
      SingleActivator(LogicalKeyboardKey.f7),
      SingleActivator(LogicalKeyboardKey.keyL, alt: true, shift: true),
      SingleActivator(LogicalKeyboardKey.keyG, control: true, alt: true),
      SingleActivator(
        LogicalKeyboardKey.keyL,
        control: true,
        shift: true,
        alt: true,
      ),
      SingleActivator(
        LogicalKeyboardKey.keyL,
        control: true,
        shift: true,
        meta: true,
      ),
    ]) {
      expect(
        () => _of([shellDock.add(_dock('test_panel', key))]),
        throwsA(
          isA<StateError>().having(
            (e) => e.message,
            'message',
            contains('is not Control and Shift with a key'),
          ),
        ),
        reason: '$key',
      );
    }
  });

  group('a key of an action of a dock (DockKey)', () {
    ShellDock withKey(SingleActivator key) => ShellDock(
      id: 'test_panel',
      label: 'Тестова панель',
      activator: _ctrlShift,
      build: (_) => const SizedBox.shrink(),
      keys: [DockKey(activator: key, run: (_) {})],
    );

    test('Alt+Shift with a letter nothing takes is allowed', () {
      final c = _of([
        shellDock.add(
          withKey(
            const SingleActivator(
              LogicalKeyboardKey.keyJ,
              alt: true,
              shift: true,
            ),
          ),
        ),
      ]);
      final dock = c.docks.singleWhere((d) => d.id == 'test_panel');
      expect(dock.keys, hasLength(1));
    });

    test('Alt+Shift+T, I, A of Chrome and Alt+Shift+D of a form are taken', () {
      for (final letter in [
        LogicalKeyboardKey.keyT,
        LogicalKeyboardKey.keyI,
        LogicalKeyboardKey.keyA,
        LogicalKeyboardKey.keyD,
      ]) {
        expect(
          () => _of([
            shellDock.add(
              withKey(SingleActivator(letter, alt: true, shift: true)),
            ),
          ]),
          throwsA(
            isA<StateError>().having(
              (e) => e.message,
              'message',
              contains('taken by the program'),
            ),
          ),
          reason: letter.keyLabel,
        );
      }
    });

    test('Alt+Shift with no letter, Alt alone, Ctrl+Alt, the key of the '
        'dock itself are refused', () {
      for (final key in const [
        SingleActivator(LogicalKeyboardKey.f2, alt: true, shift: true),
        SingleActivator(LogicalKeyboardKey.keyJ, alt: true),
        SingleActivator(LogicalKeyboardKey.keyJ, control: true, alt: true),
        _ctrlShift,
      ]) {
        expect(
          () => _of([shellDock.add(withKey(key))]),
          throwsA(isA<StateError>()),
          reason: '$key',
        );
      }
    });

    test('a letter by its place: «ь» of the Ukrainian layout is M', () {
      expect(
        ShellKeys.placeOf(LogicalKeyboardKey.keyM),
        PhysicalKeyboardKey.keyM,
      );
      expect(
        ShellKeys.placeOf(LogicalKeyboardKey.keyA),
        PhysicalKeyboardKey.keyA,
      );
      expect(
        ShellKeys.placeOf(LogicalKeyboardKey.keyZ),
        PhysicalKeyboardKey.keyZ,
      );
      expect(ShellKeys.placeOf(LogicalKeyboardKey.f2), isNull);
    });
  });

  test('one key of a dock and of an action is refused', () {
    expect(
      () => _of([
        shellDock.add(_dock('test_panel', _ctrlShift)),
        shellTopBarAction.add(
          TopBarAction(
            id: 'test_action',
            icon: DsIcons.bolt,
            tooltip: 'Тестова дія',
            activator: _ctrlShift,
            onPressed: (_) {},
          ),
        ),
      ]),
      throwsA(
        isA<StateError>().having(
          (e) => e.message,
          'message',
          contains('one key'),
        ),
      ),
    );
  });

  test('two docks with one key or one id are refused', () {
    expect(
      () => _of([
        shellDock.add(_dock('test_panel', _ctrlShift)),
        shellDock.add(_dock('other_test_panel', _ctrlShift)),
      ]),
      throwsA(isA<StateError>()),
    );
    expect(
      () => _of([
        shellDock.add(_dock('test_panel', _ctrlShift)),
        shellDock.add(_dock('test_panel', _key(LogicalKeyboardKey.keyF))),
      ]),
      throwsA(isA<StateError>()),
    );
  });

  test('an id off its pattern is refused', () {
    expect(
      () => _of([shellDock.add(_dock('Test-Panel', _ctrlShift))]),
      throwsA(isA<StateError>()),
    );
  });

  test('an action of a dock no module adds is refused', () {
    final lost = _dock('test_panel', _ctrlShift);
    expect(
      () => _of([
        shellTopBarAction.add(
          TopBarAction.openDock(lost, icon: DsIcons.module),
        ),
      ]),
      throwsA(isA<StateError>()),
    );
  });

  test('the start checks the modules before the first frame', () {
    expect(
      () => startOverrides([
        ...clientModules,
        ClientModule(
          'test_panel',
          label: 'Тестова панель',
          contributes: [
            shellDock.add(_dock('test_panel', _key(LogicalKeyboardKey.keyD))),
          ],
        ),
      ]),
      throwsA(isA<StateError>()),
    );
    expect(startOverrides(withTestPanel()), hasLength(3));
  });

  test('the keys of the dock itself are in the table of the taken keys', () {
    expect(ShellKeys.isTaken(ShellKeys.dockWider), isTrue);
    expect(ShellKeys.isTaken(ShellKeys.dockNarrower), isTrue);
    expect(ShellKeys.isTaken(testPanelKey), isFalse);
  });
}

SingleActivator _key(LogicalKeyboardKey key) =>
    SingleActivator(key, control: true, shift: true);
