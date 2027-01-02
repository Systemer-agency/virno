import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/foundation.dart' show ValueListenable;
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/models/sections.dart';
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/input_mode/input_mode.dart';
import '../../../features/auth/auth_controller.dart';
import '../../../features/auth/user_chip.dart';
import '../nav_highlight/nav_highlight.dart';
import '../nav_ink/nav_ink.dart';
import '../shell_keys.dart';

/// The side menu: the logo, the business sections with their pictures and, under
/// them, «Згорнути меню» and «Вийти». It lies on paper; the entry of the open
/// section has the colour of its page and runs into it.
///
/// It shows the sections with their names, or only their pictures ([wide]); the
/// name of a picture is then its tooltip, at its side. An entry is
/// `section:<code>` in the semantics tree.
///
/// The sections come from the server (`meta.sections`). Without any (the menu
/// has not arrived yet and none was saved), the panel waits empty; it shows
/// [loadError] with «Повторити» (`status:sections-error`,
/// `action:sections-retry`) rather than an empty column.
class SideNavigation extends StatelessWidget {
  const SideNavigation({
    super.key,
    required this.sections,
    required this.visible,
    required this.selected,
    required this.onSelect,
    this.wide,
    this.onFold,
    this.keyTips,
    this.loadError,
    this.onRetry,
  });

  /// The section the logo opens, which is the first entry too.
  static const homeCode = 'main';

  /// «Згорнути меню» / «Розгорнути меню» under the sections
  /// (`action:nav-fold`); `null` where there is no choice (a phone).
  final VoidCallback? onFold;

  final List<SectionInfo> sections;
  final List<SectionInfo> visible;
  final String? selected;
  final ValueChanged<SectionInfo> onSelect;

  /// Pictures with names (`true`) or pictures only (`false`); `null` decides by
  /// the window width: names from [wideFrom].
  final bool? wide;

  /// Whether Alt alone is held ([AltHold]): entries with a key (Alt+1…9) then
  /// show its digit in a small badge over the entry without moving anything; a
  /// touch user sees none. Otherwise the key is only in the entry's tooltip
  /// («Продаж · Alt+2»).
  final ValueListenable<bool>? keyTips;

  /// The window width from which the menu shows the names.
  static const double wideFrom = 1100;

  /// The width of the menu with names (and of a phone's drawer).
  static const double wideWidth = 232;

  /// The width of the menu of pictures.
  static const double railWidth = 84;

  /// Why the menu could not be loaded (shown only without [sections]).
  final Object? loadError;
  final VoidCallback? onRetry;

  @override
  Widget build(BuildContext context) {
    final wide = this.wide ?? MediaQuery.sizeOf(context).width >= wideFrom;
    final width = wide ? wideWidth : railWidth;
    // The width animates between the two forms: the menu is laid out at its new
    // width immediately and revealed by the moving edge, so no entry is squeezed
    // frame by frame. On the first build, or with system animations off, the new
    // width applies immediately.
    return TweenAnimationBuilder<double>(
      tween: Tween(end: width),
      duration: DsMotion.of(context, DsDuration.navResize),
      curve: DsMotion.standard,
      builder: (context, shown, menu) => Container(
        width: shown,
        color: DsColors.of(context).navBackground,
        child: ClipRect(
          child: OverflowBox(
            alignment: AlignmentDirectional.centerStart,
            minWidth: width,
            maxWidth: width,
            child: menu,
          ),
        ),
      ),
      child: LayoutBuilder(
        builder: (context, box) {
          final height = _entryHeight(context, box.maxHeight);
          return Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              _NavBrand(
                home: sections.where((s) => s.code == homeCode).firstOrNull,
                wide: wide,
                onHome: onSelect,
              ),
              Flexible(
                child: sections.isEmpty
                    ? NavStatus(wide: wide, error: loadError, onRetry: onRetry)
                    : ListView(
                        shrinkWrap: true,
                        padding: const EdgeInsets.symmetric(
                          vertical: _listMargin,
                        ),
                        children: [
                          _entries(context, wide: wide, height: height),
                        ],
                      ),
              ),
              _NavFoot(wide: wide, height: height, onFold: onFold),
            ],
          );
        },
      ),
    );
  }

  /// Alt+1…9 of the section [code]: its place among the visible ones.
  SingleActivator? _keyOf(String code) => switch (visible.indexWhere(
    (s) => s.code == code,
  )) {
    final i when i >= 0 && i < ShellKeys.sectionKeys => ShellKeys.section(i),
    _ => null,
  };

  /// The height of an entry in a menu [room] high: in a low window (1280×700) the
  /// entries draw together, so that the whole menu is in sight without scrolling.
  /// A finger keeps its full target, and enlarged text its line.
  double _entryHeight(BuildContext context, double room) {
    const full = _NavItem.height;
    if (InputModeScope.of(context) == InputMode.touch || sections.isEmpty) {
      return full;
    }
    final lines = [
      for (final i in Iterable<int>.generate(sections.length))
        if (_startsGroup(i)) i,
    ];
    final entries = sections.length + _NavFoot.entries;
    final free =
        room -
        _NavBrand.height -
        2 * _listMargin -
        (lines.length + 1) * _groupGap -
        _NavFoot.margin;
    final least = MediaQuery.textScalerOf(context).scale(_NavItem.leastHeight);
    return (free / entries).floorToDouble().clamp(math.min(least, full), full);
  }

  /// Whether the entry [i] starts a part of the menu, with a line over it.
  bool _startsGroup(int i) =>
      i > 0 && _groupOf(sections[i]) != _groupOf(sections[i - 1]);

  /// The entries over the mark of the selected one, which slides to the entry of
  /// the section that opens.
  Widget _entries(
    BuildContext context, {
    required bool wide,
    required double height,
  }) {
    final at = sections.indexWhere((s) => s.code == selected);
    final looks = DsSections.maybeOf(context);
    return NavHighlight(
      selected: at < 0 ? null : at,
      mark: at < 0
          ? null
          : NavMark(
              fill:
                  looks?.of(sectionKind(sections[at])).band ??
                  DsColors.of(context).page,
              radius: _markRadius,
            ),
      inset: const EdgeInsets.only(left: _NavItem.margin),
      leads: [
        for (final i in Iterable<int>.generate(sections.length))
          _startsGroup(i) ? _groupGap : 0,
      ],
      children: [
        for (final (i, s) in sections.indexed)
          _NavItem(
            section: s,
            startsGroup: _startsGroup(i),
            selected: s.code == selected,
            wide: wide,
            entryHeight: height,
            keyTips: keyTips,
            shortcut: _keyOf(s.code),
            onTap: () => onSelect(s),
          ),
      ],
    );
  }
}

/// The tooltip of a section: its name, its [key] and why it is not in use.
String _tipOf(SectionInfo section, SingleActivator? key) => [
  if (key != null)
    '${section.label} · ${AppCommands.hint(key)}'
  else
    section.label,
  if (!section.visible) '— ${section.hiddenReason ?? 'не використовується'}',
].join(' ');

/// A tooltip that stands beside a picture of the menu of pictures, where the name
/// would be; under an entry that has its name.
Widget _named(String message, {required bool wide, required Widget child}) =>
    Tooltip(
      message: message,
      waitDuration: wide ? null : Duration.zero,
      positionDelegate: wide
          ? null
          : (at) => Offset(
              at.target.dx + SideNavigation.railWidth / 2 - DsSpace.xs,
              at.target.dy - at.tooltipSize.height / 2,
            ),
      child: child,
    );

/// The logo over the entries, its check mark alone in the menu of pictures. A
/// click on it opens «Головне»; the entry under it does the same for the keyboard
/// and a screen reader, so the logo is a picture to them.
class _NavBrand extends StatelessWidget {
  const _NavBrand({
    required this.home,
    required this.wide,
    required this.onHome,
  });

  final SectionInfo? home;
  final bool wide;
  final ValueChanged<SectionInfo> onHome;

  static const double height = 64;
  static const double _top = 14;
  static const double _start = 22;

  @override
  Widget build(BuildContext context) {
    final logo = Padding(
      padding: const EdgeInsets.only(top: _top),
      child: wide
          ? const Padding(
              padding: EdgeInsetsDirectional.only(start: _start),
              child: Align(
                alignment: AlignmentDirectional.centerStart,
                child: BrandLogo(onPanel: true, writes: true),
              ),
            )
          : const Center(child: BrandLogo.mark(onPanel: true)),
    );
    return SizedBox(
      key: const Key('nav-brand'),
      height: height,
      child: switch (home) {
        null => logo,
        final home => MouseRegion(
          cursor: SystemMouseCursors.click,
          child: GestureDetector(
            behavior: HitTestBehavior.opaque,
            excludeFromSemantics: true,
            onTap: () => onHome(home),
            child: logo,
          ),
        ),
      },
    );
  }
}

/// Under the sections: «Згорнути меню» ([onFold]) and the way out. Nobody is there
/// without a session (a server without users); the other items of the user are in
/// the `⋮` of the bar.
class _NavFoot extends ConsumerWidget {
  const _NavFoot({
    required this.wide,
    required this.height,
    required this.onFold,
  });

  final bool wide;
  final double height;
  final VoidCallback? onFold;

  /// The lines the menu keeps for it.
  static const int entries = 2;
  static const double margin = DsSpace.md;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final user = ref.watch(currentUserProvider);
    final fold = onFold;
    if (fold == null && user == null) return const SizedBox.shrink();
    final word = wide ? 'Згорнути меню' : 'Розгорнути меню';
    final exit = user == null
        ? null
        : _FootEntry(
            id: 'nav-logout',
            icon: DsIcons.logOut,
            label: wide ? 'Вийти' : null,
            tooltip: 'Вийти: ${user.name}',
            wide: wide,
            height: height,
            onTap: () => unawaited(UserChip.logout(context, ref)),
          );
    final folds = fold == null
        ? null
        : _FootEntry(
            id: 'nav-fold',
            icon: DsIcons.sideMenu,
            label: wide ? word : null,
            tooltip: wide ? null : word,
            wide: wide,
            height: height,
            onTap: fold,
          );
    return Padding(
      padding: const EdgeInsets.only(
        left: _NavItem.margin,
        right: _NavItem.margin,
        bottom: margin,
      ),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          _GroupLine(wide: wide, inset: _NavItem.margin),
          ?folds,
          ?exit,
        ],
      ),
    );
  }
}

/// A command under the sections: its sign where the pictures of the sections are,
/// and its [label].
class _FootEntry extends StatelessWidget {
  const _FootEntry({
    required this.id,
    required this.icon,
    required this.label,
    required this.tooltip,
    required this.wide,
    required this.height,
    required this.onTap,
  });

  final String id;
  final IconData icon;
  final String? label;
  final String? tooltip;
  final bool wide;
  final double height;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final colors = DsColors.of(context);
    final radius = BorderRadius.circular(_markRadius);
    final sign = Icon(icon, size: _footIcon, color: colors.navForeground);
    final entry = Material(
      type: MaterialType.transparency,
      borderRadius: radius,
      clipBehavior: Clip.antiAlias,
      child: NavInk(
        inkKey: Key(id),
        borderRadius: radius,
        onTap: onTap,
        child: SizedBox(
          height: height,
          child: switch (label) {
            null => Center(child: sign),
            final label => Row(
              children: [
                const SizedBox(width: _NavItem.padding),
                SizedBox(
                  width: _NavItem.picture,
                  child: Center(child: sign),
                ),
                const SizedBox(width: _NavItem.gap),
                Expanded(
                  child: Text(
                    label,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: DsText.body(context).copyWith(
                      color: colors.navMuted,
                      fontWeight: DsFontWeight.strong,
                    ),
                  ),
                ),
              ],
            ),
          },
        ),
      ),
    );
    return withSemanticsId('action:$id', switch (tooltip) {
      null => entry,
      final tooltip => _named(tooltip, wide: wide, child: entry),
    });
  }
}

/// The part of the menu a section belongs to: the start, the daily work, the
/// taxes and reports, the service part. A line parts one from another.
int _groupOf(SectionInfo s) => switch (s.accent) {
  _ when s.code == SideNavigation.homeCode => 0,
  AccountingArea.general ||
  AccountingArea.money ||
  AccountingArea.sales ||
  AccountingArea.purchases ||
  AccountingArea.stock ||
  AccountingArea.people => 1,
  AccountingArea.taxes || AccountingArea.reporting => 2,
  AccountingArea.service => 3,
  null => 1,
};

/// The line over a part of the menu.
class _GroupLine extends StatelessWidget {
  const _GroupLine({required this.wide, this.inset = 0});

  final bool wide;

  /// The margin the line already has from what it is in.
  final double inset;

  @override
  Widget build(BuildContext context) => SizedBox(
    height: _groupGap,
    child: Center(
      child: Container(
        height: DsLine.rule,
        margin: EdgeInsets.symmetric(horizontal: (wide ? 28 : 20) - inset),
        color: DsColors.of(context).navDivider,
      ),
    ),
  );
}

/// The panel without sections: the menu loads (empty), or it could not be
/// loaded (the message and «Повторити»).
class NavStatus extends StatelessWidget {
  const NavStatus({super.key, this.wide = true, this.error, this.onRetry});

  final bool wide;
  final Object? error;
  final VoidCallback? onRetry;

  @override
  Widget build(BuildContext context) {
    final colors = DsColors.of(context);
    // While loading, the panel waits empty: this takes a moment on a live
    // server, and no spinner keeps producing frames while a page waits for its
    // own data.
    if (error == null) return const SizedBox.shrink();
    const message = 'Не вдалося завантажити розділи';
    final retry = withSemanticsId(
      'action:sections-retry',
      wide
          ? TextButton.icon(
              key: const Key('sections-retry'),
              onPressed: onRetry,
              icon: const Icon(DsIcons.refresh),
              label: const Text('Повторити'),
              style: TextButton.styleFrom(
                foregroundColor: colors.navForeground,
                iconColor: colors.navForeground,
              ),
            )
          : ToolbarIconButton(
              key: const Key('sections-retry'),
              tooltip: '$message. Повторити',
              onPressed: onRetry,
              icon: DsIcons.refresh,
              color: colors.navForeground,
            ),
    );
    return withSemanticsId(
      'status:sections-error',
      Padding(
        padding: const EdgeInsets.all(DsSpace.lg),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Icon(DsIcons.offline, color: colors.navMuted),
            if (wide) ...[
              const SizedBox(height: DsSpace.md),
              Text(
                message,
                textAlign: TextAlign.center,
                style: TextStyle(color: colors.navForeground),
              ),
            ],
            const SizedBox(height: DsSpace.xs),
            retry,
          ],
        ),
      ),
    );
  }
}

/// The corners of the mark of the open section and of its run into the page.
const double _markRadius = 20;

/// The room over an entry that starts a part of the menu, with a line in it.
const double _groupGap = 17;

/// The room over the first entry and under the last one, where the mark runs into
/// the page.
const double _listMargin = 14;

/// The sign of a command under the sections.
const double _footIcon = 22;

class _NavItem extends StatelessWidget {
  const _NavItem({
    required this.section,
    required this.selected,
    required this.wide,
    required this.onTap,
    required this.entryHeight,
    this.startsGroup = false,
    this.keyTips,
    this.shortcut,
  });

  final SectionInfo section;
  final bool selected;
  final bool wide;

  /// The height of an entry, and the least one a low window gives it
  /// ([SideNavigation._entryHeight]): its picture and its name still fit.
  static const double height = 48;
  static const double leastHeight = 30;

  /// The margin of an entry from the edge of the menu, and of the picture from
  /// the edge of the entry.
  static const double margin = 14;
  static const double padding = 12;

  /// The picture of a section, and the room between it and the name.
  static const double picture = 34;
  static const double gap = DsSpace.lg;

  final double entryHeight;

  /// Whether a line stands over the entry ([_groupOf]).
  final bool startsGroup;

  /// Alt alone held: the digit of [shortcut] in a badge over the entry
  /// (not under a finger).
  final ValueListenable<bool>? keyTips;
  final SingleActivator? shortcut;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final colors = DsColors.of(context);
    final fg = !section.visible
        ? colors.navMuted
        : selected
        ? colors.navSelectedForeground
        : colors.navForeground;
    final touch = InputModeScope.of(context) == InputMode.touch;
    final radius = BorderRadius.circular(_markRadius);
    final drawn = SizedBox(
      width: picture,
      child: Center(
        child: GlassIcon(
          sectionPicture(section),
          size: math.min(picture, entryHeight - DsSpace.xs),
          faded: !section.visible,
        ),
      ),
    );
    final item = SizedBox(
      width: double.infinity,
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: margin),
        child: Material(
          type: MaterialType.transparency,
          borderRadius: radius,
          clipBehavior: Clip.antiAlias,
          child: NavInk(
            inkKey: Key('nav-${section.code}'),
            borderRadius: radius,
            selected: selected,
            onTap: onTap,
            child: SizedBox(
              height: entryHeight,
              child: wide
                  ? Row(
                      children: [
                        const SizedBox(width: padding),
                        drawn,
                        const SizedBox(width: gap),
                        Expanded(
                          child: Text(
                            section.label,
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                            style: DsText.body(context).copyWith(
                              color: fg,
                              fontWeight: DsFontWeight.strong,
                              fontStyle: section.visible
                                  ? null
                                  : FontStyle.italic,
                            ),
                          ),
                        ),
                      ],
                    )
                  : Semantics(
                      label: section.label,
                      child: Center(child: drawn),
                    ),
            ),
          ),
        ),
      ),
    );
    // The key in the tooltip after a dot, «Продаж · Alt+2» (on a Mac
    // «Продаж · ⌥2»); a finger has no Alt.
    final tip = _tipOf(section, touch ? null : shortcut);
    final tips = keyTips;
    final digit = shortcut?.trigger.keyLabel;
    final entry = withSemanticsId(
      'section:${section.code}',
      _named(
        tip,
        wide: wide,
        child: tips == null || digit == null || touch
            ? item
            : Stack(
                children: [
                  item,
                  ValueListenableBuilder<bool>(
                    valueListenable: tips,
                    builder: (context, held, _) => held
                        ? _NavKeyTip(
                            key: Key('nav-key-${section.code}'),
                            digit: digit,
                            wide: wide,
                          )
                        : const SizedBox.shrink(),
                  ),
                ],
              ),
      ),
    );
    if (!startsGroup) return entry;
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        _GroupLine(wide: wide),
        entry,
      ],
    );
  }
}

/// The Alt+1…9 digit over a side menu entry while Alt alone is held (like
/// Office KeyTips): on the right of an entry with its name, at the top right
/// corner of the picture without it. It overlays the entry, so nothing moves, and
/// it appears and disappears without animation. A screen reader hears the key
/// once, from the entry's tooltip.
class _NavKeyTip extends StatelessWidget {
  const _NavKeyTip({super.key, required this.digit, required this.wide});

  final String digit;
  final bool wide;

  @override
  Widget build(BuildContext context) {
    final colors = DsColors.of(context);
    final badge = ExcludeSemantics(
      child: IgnorePointer(
        child: Container(
          constraints: const BoxConstraints(minWidth: 18, minHeight: 18),
          padding: const EdgeInsets.symmetric(horizontal: DsSpace.xs),
          decoration: BoxDecoration(
            color: colors.tooltip,
            borderRadius: BorderRadius.circular(DsShape.of(context).radiusMark),
          ),
          // The box as small as its digit: not stretched to the height of
          // the entry it is centred in.
          child: Center(
            widthFactor: 1,
            heightFactor: 1,
            child: Text(
              digit,
              maxLines: 1,
              style: TextStyle(
                color: colors.onTooltip,
                fontSize: DsFontSize.small,
                fontWeight: DsFontWeight.strong,
                height: 1,
                fontFeatures: const [FontFeature.tabularFigures()],
              ),
            ),
          ),
        ),
      ),
    );
    return wide
        ? PositionedDirectional(
            end: _NavItem.margin + _NavItem.padding,
            top: 0,
            bottom: 0,
            child: Center(child: badge),
          )
        // The digit is positioned from the top right corner of the picture,
        // centred in the menu, so the width of the menu does not matter.
        : PositionedDirectional(
            start:
                SideNavigation.railWidth / 2 +
                _NavItem.picture / 2 -
                DsSpace.xs,
            top: 0,
            child: badge,
          );
  }
}
