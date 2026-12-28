import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/format/formatters.dart';
import '../../../core/format/search_text.dart';
import '../../../core/json.dart';
import '../../../core/models/models.dart';
import '../../../core/models/sections.dart';
import '../../../core/modules/active_modules.dart';
import '../../../core/providers.dart';
import '../../../core/session.dart';
import '../../../core/ui_prefs.dart';
import '../../../core/ui/app_dialog/app_dialog.dart';
import '../../../core/ui/async_view/async_view.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/input_mode/input_mode.dart';
import '../../../features/documents/document_status.dart';
import '../../../features/help/help_search.dart';
import '../../../features/help/help_source.dart';
import '../../../features/sections/menu_layout.dart';
import '../../../features/sections/section_slots.dart';
import '../../../features/sections/sections_provider.dart';
import '../../client_screens.dart';
import '../../routes.dart';
import '../../target_opener.dart';
import 'section_commands.dart';

/// Entry of the Ctrl+K command palette. Commands navigate to [location]; one
/// that opens [over] the page leaves that page under it, so «←» returns there.
class PaletteCommand {
  const PaletteCommand({
    required this.label,
    required this.category,
    required this.location,
    required this.icon,
    this.keywords = '',
    this.aliases = const [],
    this.ref,
    this.over = false,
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

  /// Whether [location] opens over the page the palette was called from: what
  /// the section of that page has, and a document.
  final bool over;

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

/// Shows the palette and returns the chosen command. [section] is the section
/// the user works in: the palette searches it before the rest of the program.
/// [typed] is already in the field (the letter that opened the search).
Future<PaletteCommand?> showCommandPalette(
  BuildContext context, {
  String? section,
  String typed = '',
}) {
  return showAppDialog<PaletteCommand>(
    context,
    builder: (_) => CommandPaletteDialog(section: section, typed: typed),
  );
}

/// A line of the palette: the title of a group, a note under it or an entry.
sealed class _Line {
  const _Line();
}

final class _Title extends _Line {
  const _Title(this.text);

  final String text;
}

final class _Note extends _Line {
  const _Note(this.text);

  final String text;
}

final class _Entry extends _Line {
  const _Entry(this.command, this.match, {this.document});

  final PaletteCommand command;
  final SearchMatch match;

  /// The document the entry opens; `null` for a command.
  final DocListItem? document;

  /// What the cursor is on while the list changes under it.
  String get id => '${command.label}\n${command.location}';

  /// Whether the query is in the name or the words of the command, not merely
  /// its letters in their order.
  bool get close => match.rank.index < SearchRank.wordStarts.index;
}

/// The one search of the program: sections, commands, reports, catalogs,
/// settings and help, and the documents by their number or counterparty.
///
/// In a section ([section]) its own actions, signals, entries and documents
/// come first, under «У розділі «Продаж»», and everything else under «У всій
/// програмі». A loose match of the section gives way to a name that the rest of
/// the program has, so «табель» in «Продаж» still opens the timesheet.
class CommandPaletteDialog extends ConsumerStatefulWidget {
  const CommandPaletteDialog({super.key, this.section, this.typed = ''});

  final String? section;
  final String typed;

  @override
  ConsumerState<CommandPaletteDialog> createState() =>
      _CommandPaletteDialogState();
}

class _CommandPaletteDialogState extends ConsumerState<CommandPaletteDialog> {
  late final _query = TextEditingController(text: widget.typed);
  final _scroll = ScrollController();

  /// The entry the arrows chose ([_Entry.id]); `null` for the first one. The
  /// answers of the server join the list later and must not move the cursor to
  /// another entry.
  String? _picked;

  /// The text the documents are searched by: the field's after a pause.
  late String _docQuery = widget.typed;
  Timer? _debounce;

  static const _itemHeight = 40.0;

  @override
  void dispose() {
    _debounce?.cancel();
    _query.dispose();
    _scroll.dispose();
    super.dispose();
  }

  void _onQuery(String _) {
    setState(() => _picked = null);
    if (_scroll.hasClients) _scroll.jumpTo(0);
    _debounce?.cancel();
    _debounce = Timer(DsDuration.searchDebounce, () {
      if (mounted) setState(() => _docQuery = _query.text);
    });
  }

  /// The documents of [types] for the query; `null` if they are not asked for.
  AsyncValue<List<DocListItem>>? _documents(
    Iterable<String> types, {
    int min = 1,
  }) {
    final org = ref.watch(activeOrgIdProvider);
    final q = _query.text.trim();
    if (org == null || types.isEmpty || q.length < min) return null;
    // The pause is not over: the answer for the previous text is not shown.
    if (_docQuery.trim() != q) return const AsyncLoading();
    return ref.watch(
      paletteDocumentsProvider((org: org, types: types.join(','), query: q)),
    );
  }

  static _Entry _documentEntry(DocListItem d, String query) {
    final label = '${d.number} від ${Fmt.date(d.date)} · ${d.typeLabel}';
    return _Entry(
      PaletteCommand(
        label: label,
        category: [
          if (d.counterparty case final c? when c.isNotEmpty) c,
          if (d.total != null) Fmt.amountIn(d.total, d.currency),
        ].join(' · '),
        location: AppRoutes.document(d.id),
        icon: DsIcons.doc,
        over: true,
      ),
      searchMatch(label, query, fuzzy: false) ??
          const SearchMatch(SearchRank.words, []),
      document: d,
    );
  }

  /// One group: what is found by its name or its words, then the documents,
  /// then what only resembles the query. A query with a digit is most likely a
  /// number: then the documents stand before what is found by its words alone
  /// (a page of the help with «00» among its accounts).
  static List<_Line> _group(
    List<_Entry> commands,
    AsyncValue<List<DocListItem>>? documents,
    String query, {
    bool saysError = true,
  }) {
    final number = _digit.hasMatch(query);
    bool first(_Entry e) =>
        number ? e.match.rank.index <= SearchRank.words.index : e.close;
    return [
      ...commands.where(first),
      for (final d in documents?.value ?? const <DocListItem>[])
        _documentEntry(d, query),
      if (saysError && (documents?.hasError ?? false))
        const _Note('Не вдалося знайти документи'),
      ...commands.where((e) => !first(e)),
    ];
  }

  static final _digit = RegExp(r'\d');

  /// The lines for the query, best first in each group, with the matched parts
  /// of each label, and whether the server is still searching the documents.
  /// An empty query lists every command.
  (List<_Line>, bool) _lines() {
    final q = _query.text.trim();
    final code = widget.section;
    final section = code == null
        ? null
        : ref.watch(paletteSectionProvider(code));
    final all = ref.watch(paletteCommandsProvider);
    final synonyms = q.isEmpty
        ? const <String, String>{}
        : ref.watch(paletteSynonymsProvider).value ?? const {};
    // Server results join the list when the server answers; the client's own
    // commands are there immediately.
    final hits = q.isEmpty
        ? const <PaletteHit>[]
        : ref.watch(paletteServerSearchProvider(q)).value ?? const [];
    List<_Entry> found(List<PaletteCommand> of, List<PaletteHit> hits) => [
      if (q.isEmpty)
        for (final c in of) _Entry(c, const SearchMatch(SearchRank.words, []))
      else
        for (final (c, m) in searchPaletteMatches(of, q, synonyms, hits))
          _Entry(c, m),
    ];

    var everywhere = found(all, hits);
    final docTypes = [
      for (final d
          in ref.watch(documentTypesProvider).value ??
              const <DocumentTypeMeta>[])
        if (!(section?.documentTypes.contains(d.code) ?? false)) d.code,
    ];
    final otherDocs = _documents(docTypes, min: paletteDocMin);
    if (section == null) {
      return (_group(everywhere, otherDocs, q), otherDocs?.isLoading ?? false);
    }

    // A setting the server found belongs to the program, not to the section.
    var here = found(section.commands, [
      for (final h in hits)
        if (h.kind != SearchItemKind.setting) h,
    ]);
    if (everywhere.any((e) => e.close)) {
      here = [
        for (final e in here)
          if (e.close) e,
      ];
    }
    final shown = <String>{};
    here = [
      for (final e in here)
        if (shown.add(e.id)) e,
    ];
    final places = {for (final e in here) e.command.location};
    everywhere = [
      for (final e in everywhere)
        if (!places.contains(e.command.location)) e,
    ];
    final docs = _documents(section.documentTypes);
    final own = _group(here, docs, q);
    // One refusal is said once, though both searches met it.
    final rest = _group(
      everywhere,
      otherDocs,
      q,
      saysError: !(docs?.hasError ?? false),
    );
    return (
      [
        if (own.isNotEmpty) ...[_Title('У розділі «${section.label}»'), ...own],
        if (rest.isNotEmpty) ...[const _Title('У всій програмі'), ...rest],
      ],
      (docs?.isLoading ?? false) || (otherDocs?.isLoading ?? false),
    );
  }

  /// Moves the cursor by [delta] entries from the line [at]; the titles are
  /// passed over.
  void _move(int delta, List<_Line> lines, int at) {
    if (at < 0) return;
    var to = at + delta;
    while (to >= 0 && to < lines.length && lines[to] is! _Entry) {
      to += delta;
    }
    if (to < 0 || to >= lines.length) {
      // The title over the first entry comes back into view.
      if (delta < 0 && _scroll.hasClients) _scroll.jumpTo(0);
      return;
    }
    setState(() => _picked = (lines[to] as _Entry).id);
    if (_scroll.hasClients) {
      final top = to * _itemHeight;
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
    final (lines, searching) = _lines();
    var selected = lines.indexWhere((l) => l is _Entry && l.id == _picked);
    if (selected < 0) selected = lines.indexWhere((l) => l is _Entry);
    final code = widget.section;
    final section = code == null
        ? null
        : ref.watch(paletteSectionProvider(code));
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
                  _move(1, lines, selected);
                  return KeyEventResult.handled;
                }
                if (key == LogicalKeyboardKey.arrowUp) {
                  _move(-1, lines, selected);
                  return KeyEventResult.handled;
                }
                if (key == LogicalKeyboardKey.enter ||
                    key == LogicalKeyboardKey.numpadEnter) {
                  if (selected >= 0) {
                    Navigator.of(context)
                        .pop((lines[selected] as _Entry).command);
                  }
                  return KeyEventResult.handled;
                }
                return KeyEventResult.ignored;
              },
              child: DsSearchField(
                key: const Key('palette-query'),
                controller: _query,
                autofocus: true,
                // The letter that opened the search stays: the next one goes
                // after it.
                selectAllOnFocus: false,
                onChanged: _onQuery,
                hint: section == null
                    ? 'Документ за номером, контрагент, звіт, довідник, '
                          'налаштування…'
                    : 'Спершу в розділі «${section.label}», далі в усій '
                          'програмі',
              ),
            ),
          ),
          const Divider(),
          Flexible(
            child: lines.isNotEmpty
                ? LayoutBuilder(
                    builder: (context, box) => ListView.builder(
                      controller: _scroll,
                      shrinkWrap: true,
                      padding: const EdgeInsets.symmetric(
                        horizontal: DsSpace.md,
                      ),
                      itemExtent: _itemHeight,
                      itemCount: lines.length,
                      itemBuilder: (context, i) => switch (lines[i]) {
                        _Title(:final text) => Padding(
                          padding: const EdgeInsets.symmetric(
                            horizontal: DsSpace.md,
                          ),
                          child: Align(
                            alignment: AlignmentDirectional.centerStart,
                            child: SectionTitle.minor(text),
                          ),
                        ),
                        _Note(:final text) => Padding(
                          padding: const EdgeInsets.symmetric(
                            horizontal: DsSpace.md,
                          ),
                          child: Align(
                            alignment: AlignmentDirectional.centerStart,
                            child: Text(
                              text,
                              style: DsText.captionMuted(context),
                            ),
                          ),
                        ),
                        final _Entry entry => _EntryRow(
                          entry: entry,
                          selected: i == selected,
                          // A long counterparty leaves room for the number.
                          placeWidth: box.maxWidth * 0.4,
                          onOpen: () =>
                              Navigator.of(context).pop(entry.command),
                        ),
                      },
                    ),
                  )
                : searching
                ? const Padding(
                    padding: EdgeInsets.all(DsSpace.xl),
                    child: DsLoadingDelay(child: DsSpinner()),
                  )
                : const EmptyState(
                    icon: DsIcons.searchOff,
                    message: 'Нічого не знайдено',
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

/// An entry of the palette: its icon (a document has its status), its name with
/// what the query found in it, and where it is.
class _EntryRow extends ConsumerWidget {
  const _EntryRow({
    required this.entry,
    required this.selected,
    required this.placeWidth,
    required this.onOpen,
  });

  final _Entry entry;
  final bool selected;

  /// The most the place of the entry takes at the end of the row.
  final double placeWidth;
  final VoidCallback onOpen;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final scheme = Theme.of(context).colorScheme;
    final round = BorderRadius.circular(DsShape.of(context).radiusControl);
    final c = entry.command;
    return Material(
      color: selected ? scheme.primaryContainer : Colors.transparent,
      borderRadius: round,
      child: InkWell(
        borderRadius: round,
        onTap: onOpen,
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: DsSpace.md),
          child: Row(
            children: [
              if (entry.document case final d?)
                // As wide as the icons of the commands.
                SizedBox(
                  width: DsSize.iconMark,
                  child: Center(
                    child: DocStatusBadge(
                      status: d.status,
                      deletionMark: d.deletionMark,
                      postable: !ref
                          .watch(recordedTypesProvider)
                          .contains(d.type),
                      iconOnly: true,
                    ),
                  ),
                )
              else
                IconMark(c.icon),
              const SizedBox(width: DsSpace.lg),
              // What the query found in the label: why the entry is here.
              Expanded(
                child: MatchText(
                  c.label,
                  ranges: entry.match.ranges,
                  selected: selected,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                ),
              ),
              const SizedBox(width: DsSpace.lg),
              ConstrainedBox(
                constraints: BoxConstraints(maxWidth: placeWidth),
                child: Text(
                  c.category,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: selected
                      ? DsText.caption(context)
                            .copyWith(color: scheme.onPrimaryContainer)
                      : DsText.caption(context),
                ),
              ),
            ],
          ),
        ),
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
