import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../../core/models/models.dart';
import '../../core/providers.dart';
import '../../core/ui/actions/app_commands.dart';
import '../../core/ui/ds/ds.dart';
import '../../shell/routes.dart';
import 'help_markdown.dart';
import 'help_models.dart';
import 'help_source.dart';

/// What a screen is about, for «?» / F1 and the help buttons of forms
/// («Довідка про документ» opens the module page at the
/// anchor `#doc-<code>`).
sealed class HelpTopic {
  const HelpTopic();
}

/// A document type: the page that has the heading `{#doc-<type>}`.
final class DocumentHelpTopic extends HelpTopic {
  const DocumentHelpTopic(this.type, {this.module});

  final String type;
  final String? module;
}

/// A report: the page of its module, at the heading named like the report
/// or at «Звіти».
final class ReportHelpTopic extends HelpTopic {
  const ReportHelpTopic(this.code, {this.module, this.label});

  final String code;
  final String? module;
  final String? label;
}

/// A catalog: the page of its module, at the heading named like the
/// catalog or at «Довідники».
final class CatalogHelpTopic extends HelpTopic {
  const CatalogHelpTopic(this.type, {this.module, this.label});

  final String type;
  final String? module;
  final String? label;
}

/// A fixed page (a special screen: Z-report import, costing, FOP panel).
final class PageHelpTopic extends HelpTopic {
  const PageHelpTopic(this.page, {this.anchor});

  final String page;
  final String? anchor;
}

/// Page id and heading anchor of the help.
typedef HelpTarget = ({String page, String? anchor});

bool _hasAnchor(HelpPageMeta p, String anchor) =>
    p.headings.any((h) => h.anchor == anchor);

String _norm(String s) => headingSlug(s);

/// The module whose help pages describe [module]: the module itself when a page
/// of [index] is its «home» (lists it first), otherwise a module of the same
/// «Звіти» group that has such a page ([ModuleInfo.reportGroup] of
/// `system.info.get`). So the financial statements are described with the
/// closing and the report builder with the core, matching where their reports
/// are listed. Without [modules], it is the module itself.
String helpAreaOf(
  String module,
  List<HelpPageMeta> index,
  List<ModuleInfo> modules,
) {
  bool hasHome(String m) => index.any((p) => p.modules.firstOrNull == m);
  if (hasHome(module)) return module;
  final group = modules.where((m) => m.code == module).firstOrNull?.reportGroup;
  if (group == null) return module;
  return modules
          .where(
            (m) =>
                m.code != module && m.reportGroup == group && hasHome(m.code),
          )
          .firstOrNull
          ?.code ??
      module;
}

/// Whether [page] describes the objects of [module] (the automatic
/// appendices): a page of no module describes all, otherwise one that lists
/// the module or its help area ([helpAreaOf]).
bool helpPageCovers(HelpPageMeta page, String module, String area) =>
    page.modules.isEmpty ||
    page.modules.contains(module) ||
    page.modules.contains(area);

/// Finds the help target of [topic] in [index] (`GET /help/index.json`).
/// [section] is the business section the user is in: among several pages, the
/// one of that section wins. [modules] (`system.info.get`) tell the help area
/// of a module ([helpAreaOf]). Returns `null` when no page describes the topic.
HelpTarget? resolveHelpTarget(
  List<HelpPageMeta> index,
  HelpTopic topic, {
  String? section,
  List<ModuleInfo> modules = const [],
}) {
  if (index.isEmpty) return null;
  List<HelpPageMeta> preferSection(Iterable<HelpPageMeta> pages) {
    final list = pages.toList();
    if (section == null) return list;
    return [
      ...list.where((p) => p.section == section),
      ...list.where((p) => p.section != section),
    ];
  }

  // A module's page: first the one that lists it as its first module (its
  // «home»), then any page that lists it. Summary pages (print forms, regulated
  // forms, platform) list many modules and come last.
  List<HelpPageMeta> moduleCandidates(String? module) {
    if (module == null || module.isEmpty) return const [];
    // Pages of the module's area count too (the statements are described with
    // the closing, [helpAreaOf]).
    final area = helpAreaOf(module, index, modules);
    // Core reports and catalogs (ОСВ, контрагенти…) are described on the page
    // of the section they are opened from, not on a single module page; the
    // same applies to those of the engine's area (the report builder).
    if (area == 'engine') return const [];
    bool listed(String? m) => m == module || m == area;
    final home = index.where((p) => listed(p.modules.firstOrNull));
    final others = index.where(
      (p) => p.modules.any(listed) && !listed(p.modules.firstOrNull),
    );
    return [
      ...preferSection(home),
      ...others.where((p) => p.modules.length <= 3),
    ];
  }

  HelpTarget? atHeading(
    List<HelpPageMeta> pages,
    String? label,
    String groupAnchor,
  ) {
    if (label != null && label.isNotEmpty) {
      final slug = _norm(label);
      for (final p in pages) {
        final h = p.headings.where((h) => _norm(h.text) == slug).firstOrNull;
        if (h != null) return (page: p.id, anchor: h.anchor);
      }
    }
    final p = pages.firstOrNull;
    if (p == null) return null;
    return (
      page: p.id,
      anchor: _hasAnchor(p, groupAnchor) ? groupAnchor : null,
    );
  }

  switch (topic) {
    case DocumentHelpTopic(:final type, :final module):
      final anchor = 'doc-$type';
      final holder = preferSection(index.where((p) => _hasAnchor(p, anchor)))
          .firstOrNull;
      if (holder != null) return (page: holder.id, anchor: anchor);
      final page = moduleCandidates(module).firstOrNull;
      return page == null ? null : (page: page.id, anchor: null);
    case ReportHelpTopic(:final module, :final label):
      return atHeading(moduleCandidates(module), label, 'звіти');
    case CatalogHelpTopic(:final module, :final label):
      return atHeading(moduleCandidates(module), label, 'довідники');
    case PageHelpTopic(:final page, :final anchor):
      final p = index.where((p) => p.id == page).firstOrNull;
      if (p == null) return null;
      return (
        page: p.id,
        anchor: anchor != null && _hasAnchor(p, anchor) ? anchor : null,
      );
  }
}

/// Help location of [topic]: the resolved page when the index is loaded,
/// otherwise a location the help viewer resolves itself once it loads
/// (`/help?anchor=doc-…&section=…`).
String helpLocationFor(
  List<HelpPageMeta>? index,
  HelpTopic topic, {
  String? section,
  List<ModuleInfo> modules = const [],
}) {
  if (index != null) {
    final t = resolveHelpTarget(
      index,
      topic,
      section: section,
      modules: modules,
    );
    if (t != null) {
      return AppRoutes.help(t.page, anchor: t.anchor, section: section);
    }
  }
  return switch (topic) {
    DocumentHelpTopic(:final type) => AppRoutes.helpFor(
      anchor: 'doc-$type',
      section: section,
    ),
    PageHelpTopic(:final page, :final anchor) => AppRoutes.help(
      page,
      anchor: anchor,
      section: section,
    ),
    _ => AppRoutes.helpFor(section: section),
  };
}

/// The help topic of the screen that is currently open (set by
/// [HelpTopicScope]).
class ContextHelpNotifier extends Notifier<HelpTopic?> {
  Object? _owner;

  @override
  HelpTopic? build() => null;

  void set(Object owner, HelpTopic? topic) {
    // Callbacks run after a frame: the container may be gone already.
    if (!ref.mounted) return;
    _owner = owner;
    state = topic;
  }

  /// Clears the topic only when [owner] set it (a newer screen may have
  /// replaced it already).
  void clear(Object owner) {
    if (!ref.mounted || !identical(_owner, owner)) return;
    _owner = null;
    state = null;
  }
}

final contextHelpProvider = NotifierProvider<ContextHelpNotifier, HelpTopic?>(
  ContextHelpNotifier.new,
);

/// Declares the help topic of the screen below it for «?» / F1.
class HelpTopicScope extends ConsumerStatefulWidget {
  const HelpTopicScope({super.key, required this.topic, required this.child});

  final HelpTopic? topic;
  final Widget child;

  @override
  ConsumerState<HelpTopicScope> createState() => _HelpTopicScopeState();
}

class _HelpTopicScopeState extends ConsumerState<HelpTopicScope> {
  late final ContextHelpNotifier _notifier;

  void _publish() {
    final topic = widget.topic;
    // Providers may not change during build: publish after the frame.
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _notifier.set(this, topic);
    });
  }

  @override
  void initState() {
    super.initState();
    _notifier = ref.read(contextHelpProvider.notifier);
    _publish();
  }

  @override
  void didUpdateWidget(HelpTopicScope old) {
    super.didUpdateWidget(old);
    if (!_sameTopic(old.topic, widget.topic)) _publish();
  }

  @override
  void dispose() {
    final notifier = _notifier;
    final owner = this;
    // Removing the topic during the unmount of the tree is a provider
    // change during build of the next screen; do it after the frame.
    WidgetsBinding.instance.addPostFrameCallback((_) => notifier.clear(owner));
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => widget.child;
}

bool _sameTopic(HelpTopic? a, HelpTopic? b) => switch ((a, b)) {
  (final DocumentHelpTopic a, final DocumentHelpTopic b) => a.type == b.type,
  (final ReportHelpTopic a, final ReportHelpTopic b) => a.code == b.code,
  (final CatalogHelpTopic a, final CatalogHelpTopic b) => a.type == b.type,
  (final PageHelpTopic a, final PageHelpTopic b) =>
    a.page == b.page && a.anchor == b.anchor,
  (null, null) => true,
  _ => false,
};

/// «Можливості» button of a form or a special screen: opens the capability
/// page at the anchor of [topic].
class HelpTopicButton extends ConsumerWidget {
  const HelpTopicButton({
    super.key,
    required this.topic,
    this.section,
    this.label = 'Можливості',
    this.compact = false,
  });

  final HelpTopic topic;
  final String? section;
  final String label;

  /// Icon only (forms with many buttons).
  final bool compact;

  /// F1 opens the help (the shell binds it).
  static const helpKey = SingleActivator(LogicalKeyboardKey.f1);

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    void open() {
      final index = ref.read(helpIndexProvider).value;
      final modules = ref.read(systemInfoProvider).value?.modules;
      context.go(
        helpLocationFor(
          index,
          topic,
          section: section,
          modules: modules ?? const [],
        ),
      );
    }

    if (compact) {
      return ToolbarIconButton(
        key: const Key('help-topic'),
        tooltip: AppCommands.withKey(context, label, helpKey),
        icon: Icons.help_outline,
        onPressed: open,
      );
    }
    return OutlinedButton.icon(
      key: const Key('help-topic'),
      onPressed: open,
      icon: const Icon(Icons.help_outline),
      label: Text(label),
    );
  }
}
