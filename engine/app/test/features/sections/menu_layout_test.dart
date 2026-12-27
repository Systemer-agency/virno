// Checks virno's own layout of the menu over the server's sections
// (`menu_layout.dart`): «Довідники» as a block of «Адміністрування», topics
// instead of kinds, and nothing lost whatever an update from chekchek adds.
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/models/sections.dart';
import 'package:oblik/features/sections/menu_layout.dart';
import 'package:oblik/features/sections/sections_provider.dart';

import '../../support/fixtures_sections.dart';

const _profiles = ['trade', 'fop'];

SectionItem _item(MenuItemKind kind, String code) =>
    SectionItem(kind: kind, code: code, label: code);

SectionItem _catalog(String code) => _item(MenuItemKind.catalog, code);

SectionItem _screen(String code) => _item(MenuItemKind.processor, code);

SectionInfo _section(String code, int order, List<SectionItem> items) =>
    SectionInfo(
      code: code,
      label: code,
      order: order,
      groups: [SectionGroup(code: 'g', label: 'g', items: items)],
    );

/// The groups of [s] by name, with the codes of their items.
Map<String, List<String>> _groups(SectionInfo s) => {
  for (final g in s.groups) g.label: [for (final i in g.items) i.code],
};

SectionInfo _admin(List<SectionInfo> menu) =>
    menu.singleWhere((s) => s.code == adminSection);

/// The screens (`ProcessorMeta`) of «Адміністрування» and «Довідники» in the
/// source of the server: the recorded menus may be older than it.
Map<String, Set<String>> _serverScreens() {
  final declared = RegExp(
    r'ProcessorMeta::new\(\s*"([^"]+)",\s*"[^"]+",\s*'
    r'Section::(Admin|Catalogs)\.code\(\)',
  );
  final screens = <String, Set<String>>{};
  for (final root in ['../crates', '../../modules']) {
    for (final f in Directory(root).listSync(recursive: true)) {
      if (f is! File || !f.path.endsWith('.rs')) continue;
      for (final m in declared.allMatches(f.readAsStringSync())) {
        (screens[m.group(2)!.toLowerCase()] ??= {}).add(m.group(1)!);
      }
    }
  }
  return screens;
}

void main() {
  test('«Довідники» are a block of «Адміністрування», not an entry', () {
    for (final profile in _profiles) {
      final menu = parseSections(visibleOnly(recordedSections(profile)));
      expect(menu.map((s) => s.code), isNot(contains('catalogs')));
      expect(menu.last.code, 'admin', reason: profile);
      expect(_admin(menu).annex?.label, 'Довідники');
    }
  });

  test('every entry of the server is in the arranged menu once', () {
    for (final profile in _profiles) {
      final recorded = recordedSections(profile);
      List<String> codes(Iterable<SectionInfo> sections) => [
        for (final s in sections)
          for (final i in s.ownItems) '${s.code}/${i.kind.name}/${i.code}',
      ]..sort();
      expect(
        codes(parseSections(recorded).expand((s) => s.parts)),
        codes([for (final s in recorded) SectionInfo.fromJson(asJsonMap(s))]),
        reason: profile,
      );
    }
  });

  // Fails after an update from chekchek that adds a screen: give it a topic in
  // `adminTopics` and an icon (until then the program shows it in «Інше», with
  // the icon of a processing).
  test('each screen the server has in «Адміністрування» and «Довідники» has an '
      'icon, and in «Адміністрування» a topic', () {
    final screens = _serverScreens();
    final admin = screens[adminSection]!;
    expect(admin.length, greaterThan(12), reason: 'the source is read');
    expect(screens[catalogsSection], isNotEmpty);
    final topics = {for (final t in adminTopics) ...t.items};
    expect(admin.difference(topics), isEmpty);
    // A topic does not name a screen that the server no longer has.
    expect(topics.difference(admin), {'audit_journal'});
    for (final code in [...topics, ...screens[catalogsSection]!]) {
      expect(menuItemIcon(code), isNotNull, reason: code);
    }
    for (final profile in _profiles) {
      final menu = _admin(parseSections(recordedSections(profile)));
      expect(_groups(menu).keys, isNot(contains('Інше')), reason: profile);
    }
  });

  test('the screens of «Адміністрування» are grouped by topic; two entries '
      'never have one name', () {
    final admin = _admin(
      arrangeMenu([
        _section('admin', 15, [
          _item(MenuItemKind.report, 'audit_journal'),
          // The order of the server is not the order of the page.
          for (final t in adminTopics.reversed)
            for (final code in t.items.reversed)
              if (code != 'audit_journal') _screen(code),
        ]),
      ]),
    );
    expect(_groups(admin), {
      'База і доступ': [
        'admin.bases',
        'admin.usersScreen',
        'admin.networkScreen',
        'admin.auditScreen',
        'audit_journal',
      ],
      'Налаштування': [
        'admin.programSettings',
        'admin.interface',
        'admin.numbering',
        'admin.referenceData',
      ],
      'Довідка й підтримка': ['admin.help', 'admin.bugReportScreen'],
      'Інтеграції': [
        'admin.agentConnectScreen',
        'admin.apiDocsScreen',
        'admin.developer',
      ],
    });
    final recorded = _admin(parseSections(recordedSections('trade')));
    final names = [for (final i in recorded.ownItems) i.label];
    expect(names.toSet(), hasLength(names.length));
  });

  test('a catalog is in the group of the section that uses it; one of several '
      'sections or of «Головне» is «Основні», one of none is «Інше»', () {
    final menu = arrangeMenu([
      _section('main', 1, [_catalog('organization')]),
      _section('sales', 2, [_catalog('counterparty'), _catalog('price')]),
      _section('purchases', 3, [_catalog('counterparty')]),
      _section('hr', 4, [_catalog('position')]),
      _section('catalogs', 14, [
        _catalog('counterparty'),
        _catalog('kved'),
        _catalog('organization'),
        _catalog('position'),
        _catalog('price'),
        _screen('main.accounts'),
      ]),
      _section('admin', 15, [_screen('admin.help')]),
    ]);
    expect(_groups(_admin(menu).annex!), {
      'Основні': ['counterparty', 'organization'],
      'sales': ['price'],
      'hr': ['position'],
      'Рахунки й норми': ['main.accounts'],
      'Інше': ['kved'],
    });
  });

  test('the daily lists are «Основні» of the recorded menu', () {
    final annex = _admin(parseSections(visibleOnly(recordedSections('trade'))))
        .annex!;
    final groups = _groups(annex);
    expect(groups.keys.first, 'Основні');
    expect(
      groups['Основні'],
      containsAll(['counterparty', 'item', 'contract', 'organization']),
    );
    expect(groups.keys.last, 'Інше');
  });

  test('a screen that no topic names is shown in «Інше»', () {
    final menu = arrangeMenu([
      _section('admin', 15, [_screen('admin.help'), _screen('admin.new')]),
    ]);
    expect(_groups(_admin(menu)), {
      'Довідка й підтримка': ['admin.help'],
      'Інше': ['admin.new'],
    });
  });

  test('without «Адміністрування» in the menu, «Довідники» stay a section', () {
    final menu = arrangeMenu([
      _section('sales', 2, [_catalog('counterparty')]),
      _section('catalogs', 14, [_catalog('counterparty')]),
    ]);
    expect(menu.map((s) => s.code), ['sales', 'catalogs']);
    expect(menuSection(menu, 'catalogs'), menu.last);
    expect(menuEntryOf(menu, 'catalogs'), 'catalogs');
  });

  test('the address and the targets of «Довідники» find the block and its '
      'entry of the menu', () {
    final menu = parseSections(visibleOnly(recordedSections('trade')));
    expect(menuSection(menu, 'catalogs')?.label, 'Довідники');
    expect(menuEntryOf(menu, 'catalogs'), 'admin');
    expect(menuEntryOf(menu, 'sales'), 'sales');
    expect(menuSection(menu, 'no_such'), isNull);
    expect(menuEntryOf(menu, 'no_such'), 'no_such');
  });

  test('the summary of «Адміністрування» names its second block', () {
    final menu = arrangeMenu([
      _section('catalogs', 14, [_catalog('item')]),
      const SectionInfo(
        code: 'admin',
        label: 'Адміністрування',
        order: 15,
        groups: [],
        workspace: SectionWorkspace(
          summary: 'Ця база',
          actions: [],
          signals: [],
        ),
      ),
    ]);
    expect(_admin(menu).workspace?.summary, 'Ця база, catalogs');
  });

  group('the paths of the help pages', () {
    test('a path through «Довідники» starts at «Адміністрування»', () {
      expect(
        menuPaths(
          'У картці (Довідники → Валюти) і в «Довідники → Норми '
          'законодавства»; «Довідники» → «Валюти» → «Створити».\n'
          '«Довідники» — перелік списків.',
        ),
        'У картці (Адміністрування → Довідники → Валюти) і в '
        '«Адміністрування → Довідники → Норми законодавства»; '
        '«Адміністрування» → «Довідники» → «Валюти» → «Створити».\n'
        '«Довідники» — перелік списків.',
      );
    });

    test('a path of another section, of BAS and a heading stay', () {
      for (final line in [
        '«Закупівля» → «Довідники» → «Країни світу (ПК КС)»',
        '«Адміністрування → Довідники → Аналітика»',
        '**Де взяти в BAS / 1С.** Довідники → Контрагенти → «Ще»',
        '## Сторінка «Довідники → Аналітика»',
      ]) {
        expect(menuPaths(line), line);
      }
    });

    test('no page of the help leads through «Довідники» of the side menu', () {
      final pages = [
        for (final f in Directory('../docs/help').listSync())
          if (f is File && f.path.endsWith('.md')) f,
      ];
      expect(pages.length, greaterThan(20));
      final stray = RegExp(
        r'(?<!→ «?)(?<!BAS / 1С\.\*\* )«?Довідники»?\s+(→|⟶|->|&rarr;)',
      );
      for (final f in pages) {
        final lines = menuPaths(f.readAsStringSync()).split('\n');
        expect(
          [
            for (final l in lines)
              if (!l.startsWith('#') && stray.hasMatch(l)) l,
          ],
          isEmpty,
          reason: f.path,
        );
      }
    });
  });
}
