import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:go_router/go_router.dart';
import 'package:oblik/core/modules/active_modules.dart';
import 'package:oblik/core/modules/client_module.dart';
import 'package:oblik/core/modules/slot.dart';

/// The registry of client modules, tested on made-up modules: what a slot
/// gives, in which order, and what the provider holds.
void main() {
  const panel = Slot<String>('test.panel');
  const other = Slot<String>('test.other');
  const counts = Slot<int>('test.counts');

  GoRoute route(String path) =>
      GoRoute(path: path, builder: (_, _) => throw UnimplementedError());

  final a = ClientModule(
    'alpha',
    label: 'Альфа',
    routes: [route('/alpha')],
    contributes: [
      panel.add('a: every'),
      panel.on('invoice', 'a: invoice'),
      other.add('a: other'),
      counts.on('invoice', 1),
    ],
  );
  final b = ClientModule(
    'beta',
    label: 'Бета',
    routes: [route('/beta'), route('/beta/x')],
    contributes: [
      panel.on('invoice', 'b: invoice'),
      panel.add('b: every'),
      panel.on('act', 'b: act'),
    ],
  );

  group('ActiveModules.of', () {
    final m = ActiveModules([a, b]);

    test('gives the additions for every object without a code', () {
      expect(m.of(panel), ['a: every', 'b: every']);
      expect(m.of(other), ['a: other']);
    });

    test('gives the additions for one object with its code', () {
      expect(m.of(panel, 'invoice'), ['a: invoice', 'b: invoice']);
      expect(m.of(panel, 'act'), ['b: act']);
      expect(m.of(counts, 'invoice'), [1]);
    });

    test('keeps the order of the modules, then of a module list', () {
      expect(ActiveModules([b, a]).of(panel, 'invoice'), [
        'b: invoice',
        'a: invoice',
      ]);
    });

    test('gives nothing for an unknown code, slot or no modules', () {
      expect(m.of(panel, 'unknown'), isEmpty);
      expect(m.of(counts), isEmpty);
      expect(m.of(const Slot<String>('test.none')), isEmpty);
      expect(ActiveModules(const []).of(panel), isEmpty);
    });

    test('tells slots apart by the slot, not by the value type', () {
      expect(m.of(other, 'invoice'), isEmpty);
      expect(m.of(panel), isNot(contains('a: other')));
    });
  });

  test('ActiveModules.byCode gives the additions for objects with their '
      'codes, in the order of the modules', () {
    final m = ActiveModules([a, b]);
    expect(m.byCode(panel), [
      ('invoice', 'a: invoice'),
      ('invoice', 'b: invoice'),
      ('act', 'b: act'),
    ]);
    expect(m.byCode(counts), [('invoice', 1)]);
    // An addition for every object has no code, so it is not here.
    expect(m.byCode(other), isEmpty);
    expect(ActiveModules(const []).byCode(panel), isEmpty);
  });

  test('ActiveModules.routes are the pages of every module in order', () {
    final m = ActiveModules([a, b]);
    expect(
      [for (final r in m.routes) (r as GoRoute).path],
      ['/alpha', '/beta', '/beta/x'],
    );
    expect(ActiveModules(const []).routes, isEmpty);
  });

  test('the list of modules cannot be changed from outside', () {
    final list = [a];
    final m = ActiveModules(list);
    list.add(b);
    expect(m.modules, [a]);
    expect(() => m.modules.add(b), throwsUnsupportedError);
  });

  test('a contribution remembers its slot, code and value', () {
    final c = panel.on('invoice', 'x');
    expect(identical(c.slot, panel), isTrue);
    expect(c.code, 'invoice');
    expect(c.value, 'x');
    expect(panel.add('y').code, isNull);
  });

  group('activeModulesProvider', () {
    test('holds no module unless they are given', () {
      final container = ProviderContainer();
      addTearDown(container.dispose);
      expect(container.read(clientModulesProvider), isEmpty);
      expect(container.read(activeModulesProvider).of(panel), isEmpty);
    });

    test('reads the modules given to clientModulesProvider', () {
      final container = ProviderContainer(
        overrides: [
          clientModulesProvider.overrideWithValue([b]),
        ],
      );
      addTearDown(container.dispose);
      final m = container.read(activeModulesProvider);
      expect(m.modules, [b]);
      expect(m.of(panel), ['b: every']);
      expect(m.of(panel, 'invoice'), ['b: invoice']);
    });
  });
}
