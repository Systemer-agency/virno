import 'package:flutter/widgets.dart';

import '../../core/models/sections.dart';
import '../../core/ui/ds/icons/ds_icons.dart';

/// virno's own layout of the menu, over what the server sends
/// (`meta.sections`): «Довідники» is not an entry of the side menu but the
/// second block of the page «Адміністрування», and the lists of both blocks are
/// grouped by what they are about.
///
/// The sections, their items, their order and the rights stay the server's, as
/// in chekchek, so an update from there brings no conflict here and a new item
/// of either section is shown at once: a catalog in the group of the section
/// that uses it, a screen of «Адміністрування» that [adminTopics] does not name
/// in «Інше» (`menu_layout_test.dart` asks for a topic and an icon for it).
///
/// Without «Адміністрування» in the user's menu, «Довідники» stay a section of
/// their own.
List<SectionInfo> arrangeMenu(List<SectionInfo> sections) {
  final admin = sections.where((s) => s.code == adminSection).firstOrNull;
  final catalogs = sections.where((s) => s.code == catalogsSection).firstOrNull;
  final annex = catalogs == null
      ? null
      : _arranged(catalogs, groups: _catalogGroups(catalogs, sections));
  return [
    for (final s in sections)
      if (s == admin)
        _arranged(s, groups: _adminGroups(s), annex: annex)
      else if (s != catalogs)
        s
      else if (admin == null)
        annex!,
  ];
}

/// The code of the section that takes in [catalogsSection].
const adminSection = 'admin';

/// The code of «Довідники» in `meta.sections`, in addresses
/// (`/section/catalogs`) and in the targets of the server.
const catalogsSection = 'catalogs';

/// The section [code] of the arranged menu: an entry of it or the block of an
/// entry ([SectionInfo.annex]); `null` if the user's menu has neither.
SectionInfo? menuSection(List<SectionInfo> sections, String? code) =>
    sections.expand((s) => s.parts).where((s) => s.code == code).firstOrNull;

/// The entry of the menu whose page shows the section [code]: the section
/// itself, or the one it is a block of. A code the menu does not have stays.
String menuEntryOf(List<SectionInfo> sections, String code) =>
    sections
        .where((s) => s.parts.any((p) => p.code == code))
        .firstOrNull
        ?.code ??
    code;

/// A topic of «Адміністрування»: its name and the codes of its screens, in the
/// order of the page.
typedef AdminTopic = ({String code, String label, List<String> items});

/// The topics of «Адміністрування».
const adminTopics = <AdminTopic>[
  (
    code: 'access',
    label: 'База і доступ',
    items: [
      'admin.bases',
      'admin.usersScreen',
      'admin.networkScreen',
      'admin.auditScreen',
      'audit_journal',
    ],
  ),
  (
    code: 'settings',
    label: 'Налаштування',
    items: [
      'admin.programSettings',
      'admin.interface',
      'admin.numbering',
      'admin.referenceData',
    ],
  ),
  (
    code: 'support',
    label: 'Довідка й підтримка',
    items: ['admin.help', 'admin.bugReportScreen'],
  ),
  (
    code: 'integration',
    label: 'Інтеграції',
    items: [
      'admin.agentConnectScreen',
      'admin.apiDocsScreen',
      'admin.developer',
    ],
  ),
];

/// Names of items that differ from the server's: the report «Журнал змін»
/// stands beside the screen of the same name.
const _labels = {'audit_journal': 'Журнал змін для друку'};

/// The icons of the screens that are not a processing of data: the entry shows
/// what it opens instead of the sign «Обробка».
const _icons = <String, IconData>{
  'admin.bases': DsIcons.database,
  'admin.usersScreen': DsIcons.people,
  'admin.networkScreen': DsIcons.network,
  'admin.auditScreen': DsIcons.history,
  'audit_journal': DsIcons.print,
  'admin.programSettings': DsIcons.sliders,
  'admin.interface': DsIcons.theme,
  'admin.numbering': DsIcons.contents,
  'admin.referenceData': DsIcons.archive,
  'admin.help': DsIcons.help,
  'admin.bugReportScreen': DsIcons.bug,
  'admin.agentConnectScreen': DsIcons.robot,
  'admin.apiDocsScreen': DsIcons.plug,
  'admin.developer': DsIcons.code,
  'main.accounts': DsIcons.tree,
  'catalogs.norms': DsIcons.scales,
  'catalogs.analytics': DsIcons.tag,
};

/// The icon of the menu item [code]; `null` if the item is shown with the icon
/// of its kind.
IconData? menuItemIcon(String code) => _icons[code];

List<SectionGroup> _adminGroups(SectionInfo admin) {
  final left = {for (final i in admin.ownItems) i.code: i};
  return [
    for (final t in adminTopics)
      ?_group(t.code, t.label, [
        for (final code in t.items)
          if (left.remove(code) case final item?) _labelled(item),
      ]),
    ?_group('other', _other, [...left.values]),
  ];
}

const _other = 'Інше';

/// The catalogs by the section that uses them, in the order of the menu: those
/// of several sections (and of «Головне», which has no page) come first as
/// «Основні», those of none last. The screens of the section («План рахунків»,
/// «Норми законодавства») are a group of their own before the last one.
List<SectionGroup> _catalogGroups(
  SectionInfo catalogs,
  List<SectionInfo> sections,
) {
  final main = <SectionItem>[];
  final screens = <SectionItem>[];
  final other = <SectionItem>[];
  final bySection = <String, List<SectionItem>>{};
  for (final item in catalogs.ownItems) {
    if (item.kind != MenuItemKind.catalog) {
      screens.add(item);
      continue;
    }
    final users = [
      for (final s in sections)
        if (s != catalogs && s.containsCatalog(item.code)) s.code,
    ];
    if (users.isEmpty) {
      other.add(item);
    } else if (users.length > 1 || users.single == 'main') {
      main.add(item);
    } else {
      (bySection[users.single] ??= []).add(item);
    }
  }
  return [
    ?_group('shared', 'Основні', main),
    for (final s in sections) ?_group(s.code, s.label, bySection[s.code]),
    ?_group('screens', 'Рахунки й норми', screens),
    ?_group('unplaced', _other, other),
  ];
}

SectionGroup? _group(String code, String label, List<SectionItem>? items) =>
    items == null || items.isEmpty
    ? null
    : SectionGroup(code: code, label: label, items: items);

SectionItem _labelled(SectionItem item) => switch (_labels[item.code]) {
  final label? => item.withLabel(label),
  null => item,
};

SectionInfo _arranged(
  SectionInfo s, {
  required List<SectionGroup> groups,
  SectionInfo? annex,
}) {
  final workspace = s.workspace;
  final summary = workspace?.summary;
  return SectionInfo(
    code: s.code,
    label: s.label,
    order: s.order,
    icon: s.icon,
    accent: s.accent,
    help: s.help,
    groups: groups,
    visible: s.visible,
    hiddenReason: s.hiddenReason,
    annex: annex,
    workspace: workspace == null || annex == null || summary == null
        ? workspace
        : SectionWorkspace(
            summary: '$summary, ${annex.label.toLowerCase()}',
            actions: workspace.actions,
            signals: workspace.signals,
          ),
  );
}

/// The paths of a help page in virno's menu: «Довідники → Валюти» is written
/// «Адміністрування → Довідники → Валюти». The pages themselves keep the path
/// of chekchek, so that its updates to them bring no conflicts.
///
/// Untouched are a path that already starts elsewhere («Закупівля → Довідники →
/// …»), a path in BAS / 1С (the page about moving from it), and a heading:
/// links lead to it by its text.
String menuPaths(String page) => page
    .split('\n')
    .map(
      (line) => line.startsWith('#')
          ? line
          : line.replaceAllMapped(
              _catalogsPath,
              (m) => m[1] != null
                  ? m[0]!
                  : m[3]!.isEmpty
                  ? '${m[2]}Адміністрування → Довідники →'
                  : '«Адміністрування» → ${m[0]}',
            ),
    )
    .join('\n');

final _catalogsPath = RegExp(r'(→ «?|BAS / 1С\.\*\* )?(«?)Довідники(»?) →');
