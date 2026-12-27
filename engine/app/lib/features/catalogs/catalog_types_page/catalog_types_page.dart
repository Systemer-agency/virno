import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/format/search_text.dart';
import '../../../core/models/models.dart';
import '../../../core/models/sections.dart';
import '../../../core/providers.dart';
import '../../../core/ui/actions/app_action.dart';
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/dense_table/dense_table.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/list_builder/list_builder.dart';
import '../../../core/ui/page_frame/page_frame.dart';
import '../../../core/ui_prefs.dart';
import '../../../shell/routes.dart';
import '../../sections/menu_layout.dart';
import '../../sections/sections_provider.dart';

/// «Довідники»: the catalog types that apply to the active organization, that
/// is, those in the «Довідники» section of its menu (`meta.sections`: the
/// server leaves out a catalog whose module or condition does not apply to the
/// profile, and one the user may not read). Shows every type with «Показати всі
/// розділи» or before the menu arrives.
class CatalogTypesPage extends ConsumerStatefulWidget {
  const CatalogTypesPage({super.key});

  @override
  ConsumerState<CatalogTypesPage> createState() => _CatalogTypesPageState();
}

class _CatalogTypesPageState extends ConsumerState<CatalogTypesPage> {
  final _search = TextEditingController();

  @override
  void dispose() {
    _search.dispose();
    super.dispose();
  }

  /// The types the search finds, best first ([searchRanked]: «подінсп» finds
  /// «Податкові інспекції»; the code is searched too). Returns the same list
  /// while neither the types nor the search changes (so the table keeps its
  /// cursor).
  List<CatalogTypeMeta> _filtered(List<CatalogTypeMeta> all) {
    final q = searchFold(_search.text.trim());
    if (identical(all, _all) && q == _query) return _rows;
    _all = all;
    _query = q;
    return _rows = searchRanked(
      all,
      q,
      (t) => t.labelPlural,
      alsoOf: (t) => [t.code],
    );
  }

  List<CatalogTypeMeta>? _all;
  String _query = '';
  List<CatalogTypeMeta> _rows = const [];

  /// The types in [all] that the organization's menu lists in «Довідники»
  /// ([applicableCatalogCodes]); the same list while neither changes.
  List<CatalogTypeMeta> _applicable(
    List<CatalogTypeMeta> all,
    Set<String>? codes,
  ) {
    if (identical(all, _allTypes) && _sameCodes(codes, _codes)) {
      return _applicableRows;
    }
    _allTypes = all;
    _codes = codes;
    return _applicableRows = codes == null
        ? all
        : [
            for (final t in all)
              if (codes.contains(t.code)) t,
          ];
  }

  static bool _sameCodes(Set<String>? a, Set<String>? b) => a == null
      ? b == null
      : b != null && a.length == b.length && a.containsAll(b);

  List<CatalogTypeMeta>? _allTypes;
  Set<String>? _codes;
  List<CatalogTypeMeta> _applicableRows = const [];

  @override
  Widget build(BuildContext context) {
    final types = ref.watch(catalogTypesProvider);
    final showAll = ref.watch(
      interfacePrefsProvider.select((p) => p.showAllSections),
    );
    final codes = showAll
        ? null
        : applicableCatalogCodes(ref.watch(navSectionsProvider));
    // Codes only in the developer view.
    final showCodes = ref.watch(
      interfacePrefsProvider.select((p) => p.showTechCodes),
    );
    return PageFrame(
      title: 'Довідники',
      child: ListBuilder<CatalogTypeMeta>(
        id: 'catalogTypes',
        value: types.whenData((all) => _filtered(_applicable(all, codes))),
        onRetry: () => ref.invalidate(catalogTypesProvider),
        emptyText: 'Довідників не знайдено',
        rowKey: (t) => t.code,
        // Enter, F2 or a double click opens the list of the catalog.
        actions: (t) => [
          AppAction(
            id: 'open',
            label: 'Відкрити',
            shortcut: AppCommands.open,
            primary: true,
            enabled: t != null,
            run: () async {
              context.go(AppRoutes.catalog(t!.code));
              return null;
            },
          ),
        ],
        filters: SizedBox(
          width: 260,
          child: DsSearchField(
            controller: _search,
            onChanged: (_) => setState(() {}),
            hint: 'Пошук довідника',
          ),
        ),
        columns: [
          GridColumn(
            id: 'labelPlural',
            label: 'Довідник',
            value: (t) => t.labelPlural,
            flex: 3,
          ),
          if (showCodes)
            GridColumn(id: 'code', label: 'Код', value: (t) => t.code, flex: 2),
          GridColumn(
            id: 'hierarchical',
            role: ColumnRole.code,
            label: 'Ієрархічний',
            value: (t) => t.hierarchical ? 'Так' : '',
          ),
          GridColumn(
            id: 'orgScoped',
            label: 'Окремо за організаціями',
            value: (t) => t.orgScoped ? 'Так' : '',
          ),
        ],
      ),
    );
  }
}

/// The codes of the catalogs that the menu [sections] lists in the «Довідники»
/// section for the organization (items the organization does not use,
/// `visible: false`, are left out); `null` if the menu has no such section yet
/// (it is loading, or the user's roles leave it out), in which case nothing is
/// filtered.
Set<String>? applicableCatalogCodes(List<SectionInfo> sections) {
  final catalogs = menuSection(sections, catalogsSection);
  if (catalogs == null) return null;
  return {
    for (final i in catalogs.ownItems)
      if (i.kind == MenuItemKind.catalog && i.visible) i.code,
  };
}
