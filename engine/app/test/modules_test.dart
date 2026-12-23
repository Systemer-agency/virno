// Which modules a client build contains: `OBLIK_MODULES_OFF` removes modules by
// their server codes, together with the modules that require them, as
// `server::Composition::without` does; a misspelt code or the core fails the
// start. A build without the define has every module of the program.
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/modules/client_module.dart';
import 'package:oblik/core/modules/compose.dart' as compose;
import 'package:oblik/core/modules/compose.dart' show coreModule;
import 'package:oblik/modules.dart';

/// [compose.composeClientModules] with the requirements of this edition.
List<ClientModule> composeClientModules(
  List<ClientModule> modules, {
  required String off,
}) => compose.composeClientModules(
  modules,
  requires: serverModuleRequires,
  off: off,
);

/// The module codes in [list].
Set<String> codesOf(List<Object> list) => {
  for (final m in openClientModules)
    if (list.contains(m)) m.code,
};

void main() {
  test('a build without the define has every module of the program', () {
    expect(modulesOffDefine, isEmpty);
    expect(clientModules, openClientModules);
    expect(composeClientModules(openClientModules, off: ''), openClientModules);
    expect(
      composeClientModules(openClientModules, off: ' , '),
      openClientModules,
    );
  });

  test('a module comes off with every client part of its code', () {
    final left = composeClientModules(openClientModules, off: 'fuel');
    expect(codesOf(left), isNot(contains('fuel')));
    expect(left, hasLength(openClientModules.length - 1));
    // `hr/`, `payroll/` and `diia_city/` are all the module `payroll`
    final payroll = openClientModules.where((m) => m.code == 'payroll');
    expect(payroll, hasLength(3));
    final withoutPayroll = composeClientModules(
      openClientModules,
      off: 'payroll',
    );
    expect(withoutPayroll.where((m) => m.code == 'payroll'), isEmpty);
    // The remaining modules keep their order.
    expect(withoutPayroll, [
      for (final m in openClientModules)
        if (withoutPayroll.contains(m)) m,
    ]);
  });

  test('a module comes off with the modules that require it, as the server '
      'takes them', () {
    final left = codesOf(
      composeClientModules(openClientModules, off: 'inventory'),
    );
    for (final c in ['inventory', 'retail', 'production', 'fuel']) {
      expect(left, isNot(contains(c)), reason: c);
    }
    expect(left, containsAll(['trade', 'cash', 'vat', 'payroll']));
    final noAssets = codesOf(
      composeClientModules(openClientModules, off: ' assets ,statements'),
    );
    for (final c in ['assets', 'finance', 'statements', 'closing']) {
      expect(noAssets, isNot(contains(c)), reason: c);
    }
  });

  test('a module of the server without a client part is a known code', () {
    expect(
      composeClientModules(openClientModules, off: 'consignment,demo'),
      openClientModules,
    );
  });

  test('an unknown code and the core fail the start', () {
    expect(
      () => composeClientModules(openClientModules, off: 'fuel,fuell'),
      throwsA(
        isA<StateError>().having(
          (e) => e.message,
          'message',
          contains('unknown module `fuell`'),
        ),
      ),
    );
    expect(
      () => composeClientModules(openClientModules, off: coreModule),
      throwsA(isA<StateError>()),
    );
  });

  test('the code of a module outside the program is known to the build '
      'that has it', () {
    const extra = ClientModule('sample_x', label: 'Модуль поза програмою');
    expect(
      () => composeClientModules(openClientModules, off: extra.code),
      throwsA(isA<StateError>()),
    );
    final edition = [...openClientModules, extra];
    expect(composeClientModules(edition, off: extra.code), openClientModules);
  });

  test('the modules of the server are those of docs/api', () {
    final crates = {
      for (final f in Directory('../docs/api').listSync().whereType<File>())
        if (f.path.endsWith('.md'))
          if (RegExp(
                r'^# `([a-z_]+)` — ',
                multiLine: true,
              ).firstMatch(f.readAsStringSync())
              case final m?)
            m[1]!,
    }..remove('server');
    expect(crates, hasLength(greaterThan(15)));
    expect(serverModuleRequires.keys.toSet(), crates);
  });

  test('the requirements are those the server publishes in docs/api', () {
    // The «Потребує» column of the module table in docs/api/README.md
    // (`server::modules::requires`).
    final readme = File('../docs/api/README.md').readAsStringSync();
    final row = RegExp(
      r'^\| \[`([a-z_]+)`\]\([a-z_]+\.md\)[^|]*\|[^|]*\|([^|]*)\|',
      multiLine: true,
    );
    final published = {
      for (final m in row.allMatches(readme))
        m[1]!: {
          for (final r in RegExp(r'`([a-z_]+)`').allMatches(m[2]!)) r[1]!,
        },
    }..remove('server'); // the level of the server, not a module of a build
    expect(published, hasLength(greaterThan(15)));
    expect(serverModuleRequires, published);
  });

  test('the requirements are closed and transitive, and every client module '
      'is a module of the server', () {
    for (final MapEntry(key: code, value: requires)
        in serverModuleRequires.entries) {
      expect(requires, isNot(contains(code)), reason: code);
      expect(requires, isNot(contains(coreModule)), reason: code);
      for (final r in requires) {
        expect(serverModuleRequires.keys, contains(r), reason: '$code → $r');
        expect(requires, containsAll(serverModuleRequires[r]!), reason: code);
      }
    }
    for (final m in openClientModules) {
      expect(serverModuleRequires.keys, contains(m.code), reason: '$m');
    }
  });
}
