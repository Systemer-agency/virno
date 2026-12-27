import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/format/search_text.dart';
import '../../../core/json.dart';
import '../../../core/models/models.dart';
import '../../../core/models/sections.dart';
import '../../../core/modules/active_modules.dart';
import '../../../core/providers.dart';
import '../../../core/ui_prefs.dart';
import '../../../core/ui/app_dialog/app_dialog.dart';
import '../../../core/ui/async_view/async_view.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/input_mode/input_mode.dart';
import '../../../features/help/help_search.dart';
import '../../../features/help/help_source.dart';
import '../../../features/sections/menu_layout.dart';
import '../../../features/sections/section_slots.dart';
import '../../../features/sections/sections_provider.dart';
import '../../client_screens.dart';
import '../../routes.dart';
import '../../target_opener.dart';

/// Entry of the Ctrl+K command palette. Commands navigate to [location].
class PaletteCommand {
  const PaletteCommand({
    required this.label,
    required this.category,
    required this.location,
    required this.icon,
    this.keywords = '',
    this.aliases = const [],
    this.ref,
  });

  final String label;
  final String category;
  final String location;
  final IconData icon;
  final String keywords;

  /// Other full names of what the command opens, such as the number prefix of a
  /// document kind («ПКО»). A query equal to one of them counts as much as the
  /// name ([searchMatch]).
  final List<String> aliases;

  /// What the command opens, named as the server search names it (`api.search`:
  /// `<kind>:<ref>`, for example `DOCUMENT_TYPE:doc:hr.bonus`): a server hit
  /// raises the command's rank ([searchPaletteMatches]); `null` if none.
  final String? ref;

  String get _haystack => searchFold('$label $category $keywords');

  /// Where the name of what the command opens starts in [label]: after its
  /// kind («Облікова політика» of «Обробка: Облікова політика»).
  int get _nameStart {
    final at = label.indexOf(': ');
    return at < 0 ? 0 : at + 2;
  }

  /// How the command matches [query] by the shared rule of the client's
  /// searches ([searchMatch]): the name of what it opens exactly, from its
  /// start, by every word, by the starts of its words («звітдос» finds
  /// «**Звіт** служби **дос**тавки»), or by its letters in order; otherwise by
  /// the kind, the category and the keywords. [synonyms] (`synonyms.yaml` of
  /// the help, from a BAS word to ours: «ПКО» — «прибутковий касовий ордер»)
  /// find what nothing else does (a search for «Прийом» would find nothing,
  /// because the document is «Прийняття на роботу»). `null` if it does not
  /// match; the match ranges are in [label].
  SearchMatch? match(String query, [Map<String, String> synonyms = const {}]) {
    final start = _nameStart;
    final found = searchMatch(
      label.substring(start),
      query,
      also: [if (start > 0) label.substring(0, start - 2), category, keywords],
      aliases: aliases,
    );
    SearchMatch shifted(SearchMatch m) => SearchMatch(m.rank, [
      for (final (a, b) in m.ranges) (a + start, b + start),
    ], spread: m.spread);
    if (found != null && found.rank.index <= SearchRank.words.index) {
      return shifted(found);
    }
    // Every word of the query occurs in the whole label, kind and name together
    // («звіт оборотно», «звіт» — «Звіт: Оборотно-сальдова відомість»): this
    // ranks above keyword-only matches, and typing the whole label is an exact
    // match.
    final whole = start > 0 ? searchMatch(label, query, fuzzy: false) : null;
    if (whole != null && whole.rank.index <= SearchRank.words.index) {
      return SearchMatch(
        whole.rank == SearchRank.exact ? SearchRank.exact : SearchRank.words,
        whole.ranges,
      );
    }
    if (found != null) return shifted(found);
    return matches(query, synonyms)
        ? const SearchMatch(SearchRank.other, [])
        : null;
  }

  /// Whether every whitespace-separated word of [query] occurs in the label,
  /// the category or the keywords ([searchFold] ignores case and the way the
  /// apostrophe is written); a word with an expansion in [synonyms] also
  /// matches through that phrase.
  bool matches(String query, [Map<String, String> synonyms = const {}]) {
    final words = searchFold(query)
        .split(RegExp(r'\s+'))
        .where((w) => w.isNotEmpty);
    final h = _haystack;
    return words.every((w) {
      if (h.contains(w)) return true;
      final phrase = synonyms[w];
      return phrase != null && h.contains(phrase);
    });
  }
}

/// The synonyms of the help search (`GET /help/synonyms.yaml`, the built-in
/// list without it), lower-cased: the palette finds by them too.
final paletteSynonymsProvider = FutureProvider<Map<String, String>>((
  ref,
) async {
  Map<String, String>? loaded;
  try {
    loaded = await ref.watch(helpSourceProvider).synonyms();
  } on Object {
    loaded = null;
  }
  return {
    for (final e in (loaded ?? defaultHelpSynonyms).entries)
      searchFold(e.key): searchFold(e.value),
  };
});

/// Builds the command list from the sections, server metadata and help pages
/// («Розділ: Склад», «Довідка: Податкова накладна»). Data that failed to load
/// simply contributes no commands. A journal, catalog or report that the user
/// may not view is not offered, nor is «Створити» for a type the user may not
/// create (per the server menu, [menuAccessProvider]; «немає в меню, у пошуку
/// Ctrl+K»). Until the menu is known, the schema is offered.
final paletteCommandsProvider = Provider<List<PaletteCommand>>((ref) {
  final access = ref.watch(menuAccessProvider).value;
  // As in the menu, what does not apply to the organization (a tax invoice for
  // a non-payer, payroll catalogs without employees) is not offered; with
  // «Показати всі розділи», everything the user may view is
  final showAll = ref.watch(
    interfacePrefsProvider.select((p) => p.showAllSections),
  );
  bool offered(MenuItemKind kind, String code) {
    if (access == null) return true;
    final object = (kind: kind, code: code);
    return access.shows(object) && (showAll || access.applies(object));
  }

  final docs = [
    for (final d
        in ref.watch(documentTypesProvider).value ?? const <DocumentTypeMeta>[])
      if (offered(MenuItemKind.document, d.code)) d,
  ];
  final catalogs = [
    for (final c
        in ref.watch(catalogTypesProvider).value ?? const <CatalogTypeMeta>[])
      if (offered(MenuItemKind.catalog, c.code)) c,
  ];
  final reports = [
    for (final r
        in ref.watch(reportsMetaProvider).value ?? const <ReportMeta>[])
      if (offered(MenuItemKind.report, r.code)) r,
  ];
  final help = ref.watch(helpIndexProvider).value ?? const [];
  final screens = ref.watch(clientScreensProvider);
  final modules = ref.watch(activeModulesProvider);
  final parts = [
    for (final s in ref.watch(visibleSectionsProvider)) ...s.parts,
  ];
  return [
    // A section shown on the page of another one («Довідники» of
    // «Адміністрування») is found by its own name too.
    for (final s in parts)
      PaletteCommand(
        label: 'Розділ: ${s.label}',
        category: 'Розділ',
        location: s.code == 'main'
            ? AppRoutes.dashboard
            : AppRoutes.section(s.code),
        icon: sectionIcon(s),
      ),
    for (final s in parts)
      for (final i in s.ownItems)
        if (i.kind == MenuItemKind.processor && i.visible)
          // Exchange rates and «Опис API» have their own commands below.
          if (processorLocation(
                s.code,
                i,
                screens,
                module: processorScreenOf(modules, i.code)?.route,
              )
              case final location?
              when location != AppRoutes.exchangeRates &&
                  location != AppRoutes.apiDocs)
            PaletteCommand(
              label: 'Обробка: ${i.label}',
              category: s.label,
              location: location,
              icon: menuItemIcon(i.code) ?? DsIcons.run,
              keywords: '${i.code} ${i.hint ?? ''}',
            ),
    // «Опис API» reads only the description of the build: it is offered
    // to everyone, not only where «Адміністрування» is shown.
    const PaletteCommand(
      label: 'Опис API',
      category: 'Адміністрування',
      location: AppRoutes.apiDocs,
      icon: DsIcons.plug,
      keywords:
          'API JSON-RPC OpenRPC openrpc методи інтеграція ШІ агент '
          'рецепти схема модель',
    ),
    PaletteCommand(
      label: 'Тема оформлення',
      category: 'Налаштування',
      location: AppRoutes.interfaceSettings,
      icon: DsIcons.theme,
      // The names of the themes, the former ones too: «скарбниця» and
      // «вечорниці» (the former name of «Вечірня») find the switch.
      keywords: [
        'тема кольори вигляд інтерфейс',
        for (final t in DsThemes.all) ...t.searchWords,
      ].join(' '),
    ),
    // The lock date lives in the settings, not in «Закриття».
    const PaletteCommand(
      label: 'Дата заборони змін',
      category: 'Налаштування',
      location: AppRoutes.accountingSettings,
      icon: DsIcons.lockTime,
      keywords: 'заборона змін закритий період блокування облікова політика',
    ),
    // Exchange rates have a separate screen, so this command finds them
    // whatever the section shows («Банк і каса → Курси валют» is offered only
    // to an organization with currency). Without it, «курс» would find only the
    // help page.
    const PaletteCommand(
      label: 'Курси валют',
      category: 'Банк і каса',
      location: AppRoutes.exchangeRates,
      icon: DsIcons.exchange,
      keywords: 'курс курси валюта валюти НБУ долар євро USD EUR',
    ),
    for (final d in docs) ...[
      if (d.editable && (access?.createsDocument(d.code) ?? true))
        PaletteCommand(
          label: 'Створити: ${d.label}',
          category: 'Документ',
          location: AppRoutes.newDocument(d.code),
          icon: DsIcons.docAdd,
          keywords: 'новий ${d.code} ${_prefixOf(d)}',
          aliases: [?_aliasOf(d)],
          ref: '${SearchItemKind.documentType.wire}:${d.code}',
        ),
      // The journal by the name of one document too («Податковий статус» finds
      // «Журнал: Податкові статуси»).
      PaletteCommand(
        label: 'Журнал: ${d.labelPlural}',
        category: 'Документи',
        location: AppRoutes.documentJournal(type: d.code),
        icon: DsIcons.journal,
        keywords: '${d.code} ${_prefixOf(d)}',
        aliases: [?_aliasOf(d), d.label],
        ref: '${SearchItemKind.documentType.wire}:${d.code}',
      ),
    ],
    for (final c in catalogs) ...[
      PaletteCommand(
        label: 'Довідник: ${c.labelPlural}',
        category: 'Довідник',
        location: AppRoutes.catalog(c.code),
        icon: DsIcons.book,
        keywords: c.code,
        aliases: [c.label],
        ref: '${SearchItemKind.catalogType.wire}:${c.code}',
      ),
      // A command that a module adds to the card («Створити бак» of the vehicle
      // card): it opens the catalog list, from which the card with the command
      // is opened.
      for (final a in c.actions)
        if (a.standard == null && a.scope == CommandScope.item)
          PaletteCommand(
            label: 'Дія: ${a.label}',
            category: c.labelPlural,
            location: AppRoutes.catalog(c.code),
            icon: DsIcons.bolt,
            keywords: '${c.label} ${a.hint ?? ''}',
          ),
    ],
    for (final r in reports)
      PaletteCommand(
        label: 'Звіт: ${r.label}',
        category: 'Звіт',
        location: AppRoutes.report(r.code),
        icon: DsIcons.report,
        keywords: r.code,
        ref: '${SearchItemKind.report.wire}:${r.code}',
      ),
    for (final p in help) ...[
      PaletteCommand(
        label: 'Довідка: ${p.title}',
        category: 'Довідка',
        location: AppRoutes.help(p.id),
        icon: DsIcons.help,
        keywords: 'можливості ${p.keywords.join(' ')}',
      ),
      for (final h in p.headings)
        if (h.anchor.startsWith('doc-'))
          PaletteCommand(
            label: 'Довідка: ${h.text}',
            category: 'Довідка',
            location: AppRoutes.help(p.id, anchor: h.anchor),
            icon: DsIcons.help,
          ),
    ],
  ];
});

/// The `api.search` kinds that the palette asks the server about: the settings
/// (accounting policy options, program settings, norms), which the client has
/// no list of, and types and reports, which the client has but which the server
/// also finds by the accountant's words (a type's keywords, BAS terms, other
/// forms of a word).
const paletteServerKinds = [
  SearchItemKind.setting,
  SearchItemKind.documentType,
  SearchItemKind.catalogType,
  SearchItemKind.report,
];

/// A hit of `api.search` for the palette: its kind, its `ref`, its label
/// and the screen it opens (`target`).
class PaletteHit {
  const PaletteHit({
    required this.kind,
    required this.kindWire,
    required this.ref,
    required this.label,
    this.whole = false,
    this.target,
  });

  factory PaletteHit.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return PaletteHit(
      kind: SearchItemKind.parse(r.optString('kind')),
      kindWire: r.stringOr('kind', ''),
      ref: r.stringOr('ref', ''),
      label: r.stringOr('label', ''),
      whole: r.boolOr('whole', false),
      target: json['target'],
    );
  }

  /// `null` for a kind from a newer server ([kindWire]).
  final SearchItemKind? kind;

  /// The kind as on the wire (`DOCUMENT_TYPE`).
  final String kindWire;

  /// `doc:hr.bonus`, `policy:payroll.vacationReserve`, `setting:<code>`,
  /// `norm:<code>`.
  final String ref;
  final String label;

  /// Whether every word of the query is a word of the item's name or of its BAS
  /// words, or a close form of one (the server's `SearchItem.whole`). The
  /// palette takes only such hits, so a loose form of a word («платіжка» —
  /// «плата») or a word from the description does not push down a command typed
  /// by its name.
  final bool whole;
  final Object? target;

  /// The code after the prefix of [ref] (`hr.bonus` of `doc:hr.bonus`).
  String get code {
    final at = ref.indexOf(':');
    return at < 0 ? ref : ref.substring(at + 1);
  }

  /// Matches the [PaletteCommand.ref] of the command that opens the same thing.
  String get commandRef => '$kindWire:$code';

  /// A setting as a palette command: it opens the settings with the cursor on
  /// the option (the link of its target, `/open?t=…`); `null` if it is not a
  /// setting, or its target is one that the client does not read.
  PaletteCommand? get setting {
    if (kind != SearchItemKind.setting) return null;
    final Target screen;
    try {
      screen = Target.parse(target);
    } on TargetError {
      return null;
    }
    return PaletteCommand(
      label: 'Налаштування: $label',
      category: switch (ref.split(':').first) {
        'policy' => 'Облікова політика',
        'norm' => 'Норми законодавства',
        _ => 'Налаштування',
      },
      location: openTargetLocation(screen),
      icon: DsIcons.sliders,
      ref: commandRef,
    );
  }
}

/// Server search results for [query] in the kinds that the palette asks about
/// ([paletteServerKinds]), best first. Empty for a query of fewer than three
/// letters or when the server does not answer; the palette then has only its
/// own commands (an older server: −32601).
final paletteServerSearchProvider = FutureProvider.autoDispose
    .family<List<PaletteHit>, String>((ref, query) async {
      final q = query.trim();
      if (q.length < 3) return const [];
      try {
        final found = await ref.watch(rpcProvider).call('api.search', {
          'query': q,
          'limit': 10,
          'kinds': [for (final k in paletteServerKinds) k.wire],
        });
        final items = found is Map ? found['items'] : null;
        return [
          if (items is List)
            for (final i in items)
              if (i is Map) PaletteHit.fromJson(asJsonMap(i)),
        ];
      } on Object {
        return const [];
      }
    });

/// The commands of [all] that match [query] ([PaletteCommand.match]), best
/// first: the name typed exactly, then the names that start with it, that match
/// by its words, by the starts of their words, by the letters; then what is
/// found by its kind, keywords or a synonym. A loose match never pushes an
/// exact one down; equal matches keep the order of the list (sections,
/// processors, documents, catalogs, reports, help).
List<PaletteCommand> searchPalette(
  List<PaletteCommand> all,
  String query, [
  Map<String, String> synonyms = const {},
  List<PaletteHit> hits = const [],
]) => [
  for (final (c, _) in searchPaletteMatches(all, query, synonyms, hits)) c,
];

/// [searchPalette] plus how each command matched, so that the palette can
/// highlight the matched parts of its label.
///
/// [hits] is what the server search found ([paletteServerSearchProvider]). A
/// type or a report it found raises its commands to [SearchRank.keywords] (the
/// accountant's words: «премія» — «Заохочення»), and a setting it found is a
/// separate command at that rank («резерв відпусток» — «Забезпечення виплат
/// відпусток (471)»), in the server's order. A typed name ranks above them,
/// loose matches of a name below.
List<(PaletteCommand, SearchMatch)> searchPaletteMatches(
  List<PaletteCommand> all,
  String query, [
  Map<String, String> synonyms = const {},
  List<PaletteHit> hits = const [],
]) {
  final byServer = <String, int>{};
  final settings = <PaletteCommand>[];
  for (final (i, h) in hits.where((h) => h.whole).indexed) {
    byServer.putIfAbsent(h.commandRef, () => i);
    if (h.setting case final c?) settings.add(c);
  }
  SearchMatch? lifted(PaletteCommand c, SearchMatch? m) {
    final at = byServer[c.ref];
    if (at == null) return m;
    final server = SearchMatch(SearchRank.keywords, const [], spread: at);
    return m == null || server.compareTo(m) < 0 ? server : m;
  }

  final found = [
    for (final (i, c) in [...all, ...settings].indexed)
      if (lifted(c, c.match(query, synonyms)) case final m?) (i, m, c),
  ];
  found.sort((a, b) {
    final byMatch = a.$2.compareTo(b.$2);
    return byMatch != 0 ? byMatch : a.$1.compareTo(b.$1);
  });
  return [for (final (_, m, c) in found) (c, m)];
}

/// «ПКО» of «ПКО-000001»: the documents are found by it.
String _prefixOf(DocumentTypeMeta d) =>
    d.numberPrefix.replaceAll(RegExp(r'[-\s]+$'), '');

/// [_prefixOf] as a full name of the document kind: «пко» ⏎ picks the cash
/// receipt order ahead of a name whose words merely start with «п», «к», «о»;
/// none without a prefix.
String? _aliasOf(DocumentTypeMeta d) {
  final prefix = _prefixOf(d);
  return prefix.isEmpty ? null : prefix;
}

/// Where a section's processor opens: its route if the client has that screen
/// ([screens], from `clientScreensProvider`), otherwise the page that a module
/// draws for it ([module], `processorScreenOf(…)?.route`), otherwise the form
/// built from its method; `null` if nowhere.
String? processorLocation(
  String section,
  SectionItem i,
  Set<String> screens, {
  String? module,
}) {
  final route = i.route;
  if (route != null && route.isNotEmpty && isClientRoute(route, screens)) {
    return route;
  }
  if (module != null) return module;
  return i.method != null ? AppRoutes.processor(section, i.code) : null;
}

/// Shows the palette and returns the chosen command.
Future<PaletteCommand?> showCommandPalette(BuildContext context) {
  return showAppDialog<PaletteCommand>(
    context,
    builder: (_) => const CommandPaletteDialog(),
  );
}

class CommandPaletteDialog extends ConsumerStatefulWidget {
  const CommandPaletteDialog({super.key});

  @override
  ConsumerState<CommandPaletteDialog> createState() =>
      _CommandPaletteDialogState();
}

class _CommandPaletteDialogState extends ConsumerState<CommandPaletteDialog> {
  final _query = TextEditingController();
  final _scroll = ScrollController();
  int _selected = 0;

  static const _itemHeight = 40.0;

  @override
  void dispose() {
    _query.dispose();
    _scroll.dispose();
    super.dispose();
  }

  /// The commands for the query, best first, with the matched parts of each
  /// label; for an empty query, every command without ranges.
  List<(PaletteCommand, SearchMatch)> _filtered(List<PaletteCommand> all) {
    final q = _query.text.trim();
    if (q.isEmpty) {
      return [
        for (final c in all) (c, const SearchMatch(SearchRank.words, [])),
      ];
    }
    final synonyms = ref.watch(paletteSynonymsProvider).value ?? const {};
    // Server results join the list when the server answers; the client's own
    // commands are there immediately.
    final hits = ref.watch(paletteServerSearchProvider(q)).value ?? const [];
    return searchPaletteMatches(all, q, synonyms, hits);
  }

  void _move(int delta, int count) {
    if (count == 0) return;
    setState(() => _selected = (_selected + delta).clamp(0, count - 1));
    if (_scroll.hasClients) {
      final top = _selected * _itemHeight;
      final pos = _scroll.position;
      if (top < pos.pixels) {
        _scroll.jumpTo(top);
      } else if (top + _itemHeight > pos.pixels + pos.viewportDimension) {
        _scroll.jumpTo(top + _itemHeight - pos.viewportDimension);
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    final items = _filtered(ref.watch(paletteCommandsProvider));
    final selected = items.isEmpty ? -1 : _selected.clamp(0, items.length - 1);
    final scheme = Theme.of(context).colorScheme;
    final round = BorderRadius.circular(DsShape.of(context).radiusControl);
    return AppDialog.frame(
      key: const Key('command-palette'),
      size: DialogSize.medium,
      top: true,
      child: Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          Padding(
            padding: const EdgeInsets.all(DsSpace.lg),
            child: Focus(
              onKeyEvent: (node, event) {
                if (event is! KeyDownEvent && event is! KeyRepeatEvent) {
                  return KeyEventResult.ignored;
                }
                final key = event.logicalKey;
                if (key == LogicalKeyboardKey.arrowDown) {
                  _move(1, items.length);
                  return KeyEventResult.handled;
                }
                if (key == LogicalKeyboardKey.arrowUp) {
                  _move(-1, items.length);
                  return KeyEventResult.handled;
                }
                if (key == LogicalKeyboardKey.enter ||
                    key == LogicalKeyboardKey.numpadEnter) {
                  if (selected >= 0) {
                    Navigator.of(context).pop(items[selected].$1);
                  }
                  return KeyEventResult.handled;
                }
                return KeyEventResult.ignored;
              },
              child: DsSearchField(
                key: const Key('palette-query'),
                controller: _query,
                autofocus: true,
                onChanged: (_) => setState(() => _selected = 0),
                hint: 'Що відкрити? Документ, звіт, довідник, налаштування…',
              ),
            ),
          ),
          const Divider(),
          Flexible(
            child: items.isEmpty
                ? const EmptyState(
                    icon: DsIcons.searchOff,
                    message: 'Нічого не знайдено',
                  )
                : ListView.builder(
                    controller: _scroll,
                    shrinkWrap: true,
                    padding: const EdgeInsets.symmetric(horizontal: DsSpace.md),
                    itemExtent: _itemHeight,
                    itemCount: items.length,
                    itemBuilder: (context, i) {
                      final (c, found) = items[i];
                      return Material(
                        color: i == selected
                            ? scheme.primaryContainer
                            : Colors.transparent,
                        borderRadius: round,
                        child: InkWell(
                          borderRadius: round,
                          onTap: () => Navigator.of(context).pop(c),
                          child: Padding(
                            padding: const EdgeInsets.symmetric(
                              horizontal: DsSpace.md,
                            ),
                            child: Row(
                              children: [
                                IconMark(c.icon),
                                const SizedBox(width: DsSpace.lg),
                                // What the query found in the label:
                                // why the command is here.
                                Expanded(
                                  child: MatchText(
                                    c.label,
                                    ranges: found.ranges,
                                    selected: i == selected,
                                    maxLines: 1,
                                    overflow: TextOverflow.ellipsis,
                                  ),
                                ),
                                const SizedBox(width: DsSpace.lg),
                                Text(
                                  c.category,
                                  style: i == selected
                                      ? DsText.caption(context).copyWith(
                                          color: scheme.onPrimaryContainer,
                                        )
                                      : DsText.caption(context),
                                ),
                              ],
                            ),
                          ),
                        ),
                      );
                    },
                  ),
          ),
          if (InputModeScope.of(context) != InputMode.touch) ...[
            const SizedBox(height: DsSpace.md),
            const Divider(),
            const _PaletteKeys(),
          ] else
            const SizedBox(height: DsSpace.md),
        ],
      ),
    );
  }
}

/// The keys of the palette, under its list: a finger has none.
class _PaletteKeys extends StatelessWidget {
  const _PaletteKeys();

  static const _keys = [
    (['↑', '↓'], 'вибрати'),
    (['Enter'], 'відкрити'),
    (['Esc'], 'закрити'),
  ];

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.symmetric(
      horizontal: DsSpace.xl,
      vertical: DsSpace.md,
    ),
    child: ExcludeSemantics(
      child: Wrap(
        spacing: DsSpace.xl,
        runSpacing: DsSpace.xs,
        children: [
          for (final (caps, what) in _keys)
            Row(
              mainAxisSize: MainAxisSize.min,
              spacing: DsSpace.xs,
              children: [
                for (final cap in caps) KeyCap(cap),
                Text(what, style: DsText.caption(context)),
              ],
            ),
        ],
      ),
    ),
  );
}
