import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/format/period.dart';
import '../../../core/models/models.dart';
import '../../../core/models/sections.dart';
import '../../../core/models/target.dart';
import '../../../core/modules/active_modules.dart';
import '../../../core/providers.dart';
import '../../../core/session.dart';
import '../../../core/ui_prefs.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../features/sections/menu_layout.dart';
import '../../../features/sections/section_page/workspace_actions/workspace_actions.dart';
import '../../../features/sections/section_page/workspace_data.dart';
import '../../../features/sections/section_slots.dart';
import '../../../features/sections/sections_provider.dart';
import '../../client_screens.dart';
import '../../routes.dart';
import '../../target_place.dart';
import 'command_palette.dart';

/// The section the user works in, as the palette searches it first: its name,
/// its commands and the types of its documents.
class PaletteSection {
  const PaletteSection({
    required this.label,
    required this.commands,
    required this.documentTypes,
  });

  final String label;

  /// The actions of the section («Створити»), its signals («Потребує уваги»)
  /// and the entries of «Усе в розділі», in the order of its page.
  final List<PaletteCommand> commands;

  final List<String> documentTypes;
}

/// The [PaletteSection] of the section [code]; `null` on «Робочий стіл», which
/// is about the whole program, and for a section the menu does not have.
final paletteSectionProvider = Provider.autoDispose
    .family<PaletteSection?, String>((ref, code) {
      if (code == 'main') return null;
      final sections = ref.watch(sectionsProvider).value ?? const [];
      final entry = menuEntryOf(sections, code);
      final section = sections.where((s) => s.code == entry).firstOrNull;
      if (section == null) return null;

      final screens = ref.watch(clientScreensProvider);
      final modules = ref.watch(activeModulesProvider);
      final showAll = ref.watch(
        interfacePrefsProvider.select((p) => p.showAllSections),
      );
      // The same command of the whole program lends its icon and the words it
      // is found by («РН» of the numbers, the code, the words of the server).
      final known = <String, PaletteCommand>{};
      for (final c in ref.watch(paletteCommandsProvider)) {
        known.putIfAbsent(c.location, () => c);
      }

      PaletteCommand command(
        String label,
        String place,
        String location,
        IconData icon, {
        String? hint,
      }) {
        final same = known[location];
        return PaletteCommand(
          label: label,
          category: place,
          location: location,
          icon: same?.icon ?? icon,
          keywords: [?same?.keywords, ?hint].join(' '),
          aliases: same?.aliases ?? const [],
          ref: same?.ref,
          over: true,
        );
      }

      String? place(Target target) => switch (targetPlace(
        target,
        sections: sections,
        screens: screens,
        moduleScreen: (code, period) => processorScreenOf(
          modules,
          code,
        )?.location(period: Period.tryParse(period)),
      )) {
        TargetRoute(:final location) => location,
        TargetNowhere() => null,
      };

      String? itemLocation(SectionItem i) => switch (i.kind) {
        MenuItemKind.document => AppRoutes.documentJournal(type: i.code),
        MenuItemKind.catalog => AppRoutes.catalog(i.code),
        MenuItemKind.report => AppRoutes.report(i.code, params: i.params),
        MenuItemKind.processor => processorLocation(
          section.code,
          i,
          screens,
          module: processorScreenOf(modules, i.code)?.route,
        ),
      };

      final own = section.workspace?.actions ?? const <WorkspaceAction>[];
      final actions = own.isNotEmpty
          ? own
          : section.annex?.workspace?.actions ?? const <WorkspaceAction>[];
      final counted = _counted(ref, section);
      return PaletteSection(
        label: section.label,
        documentTypes: [
          for (final i in section.items)
            if (i.kind == MenuItemKind.document) i.code,
        ],
        commands: [
          for (final a in actions)
            if (place(a.target) case final location?)
              command(
                a.label,
                workspaceActionsVerb(actions),
                location,
                workspaceActionIcon(a.target),
                hint: a.hint,
              ),
          // A signal opens the list it counts; one that is not counted yet, or
          // has nothing to show, leads to the page where its tile stands.
          for (final s in workspaceSignals(section))
            PaletteCommand(
              label: s.label,
              category: 'Потребує уваги',
              location:
                  switch (counted?.values[s.code]?.target) {
                    final t? => place(t),
                    null => null,
                  } ??
                  AppRoutes.section(section.code),
              icon: DsIcons.flag,
              over: counted?.values[s.code]?.target != null,
            ),
          for (final p in section.parts)
            for (final g in p.groups)
              for (final i in g.items)
                if (i.visible || showAll)
                  if (itemLocation(i) case final location?)
                    command(
                      i.label,
                      p == section ? g.label : '${p.label} · ${g.label}',
                      location,
                      menuItemIcon(i.code) ??
                          switch (i.kind) {
                            MenuItemKind.document => DsIcons.journal,
                            MenuItemKind.catalog => DsIcons.book,
                            MenuItemKind.report => DsIcons.report,
                            MenuItemKind.processor => DsIcons.run,
                          },
                      hint: i.hint,
                    ),
        ],
      );
    });

/// The numbers of the signals of [section] if its page has counted them: the
/// search asks the server to count nothing.
SectionSignals? _counted(Ref ref, SectionInfo section) {
  final org = ref.watch(activeOrgIdProvider);
  if (org == null) return null;
  final signals = sectionSignalsProvider(
    workspaceKey(
      org: org,
      section: section,
      period: ref.watch(workingPeriodProvider).toString(),
    ),
  );
  return ref.watch(signals.exists) ? ref.watch(signals).value : null;
}

/// What the palette looks for among the documents: the organization, the types
/// (joined with `,`) and the text.
typedef PaletteDocSearch = ({String org, String types, String query});

/// How many documents each group of the palette shows.
const paletteDocLimit = 5;

/// The least number of characters the palette looks for among the documents of
/// the whole program; among those of the section, one is enough.
const paletteDocMin = 2;

/// Up to [paletteDocLimit] documents whose number or counterparty matches the
/// text (`doc.list {types, search}`; the server searches), newest first,
/// excluding those marked for deletion.
final paletteDocumentsProvider = FutureProvider.autoDispose
    .family<List<DocListItem>, PaletteDocSearch>((ref, key) async {
      if (key.query.trim().isEmpty || key.types.isEmpty) return const [];
      final types = await viewableDocumentTypes(ref, key.types.split(','));
      if (types.isEmpty) return const [];
      final page = await ref
          .watch(apiProvider)
          .docList(
            org: key.org,
            types: types,
            search: key.query.trim(),
            includeDeleted: false,
            limit: paletteDocLimit,
            ascending: false,
          );
      return page.items;
    });
