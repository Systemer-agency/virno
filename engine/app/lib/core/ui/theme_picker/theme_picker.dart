import 'dart:async';
import 'dart:math' as math;

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../theme/theme_variant.dart';
import '../app_dialog/app_dialog.dart';
import '../ds/ds.dart';

/// The client's theme picker («Вибір теми»). The same choice everywhere: every
/// theme in the registry ([AppThemeVariant.values]) by name, with a check on the
/// current one.
///
/// * [ThemePicker.cards]: the cards of «Налаштування інтерфейсу», each with the
///   program in miniature in the colours of its theme;
/// * [showThemeSheet]: the names in a window (a bottom sheet on a phone), from
///   the «Тема» item of `⋮` in the top bar at any width.
///
/// Keyboard: Tab to the cards, the arrows move between them, Enter chooses. A choice
/// applies immediately and is kept where the theme is kept
/// ([themeVariantProvider], `ui.theme` of this computer).
class ThemePicker extends ConsumerWidget {
  /// The cards in the settings.
  const ThemePicker.cards({super.key});

  /// The name of the choice.
  static const label = 'Тема';

  /// The key of [variant]'s entry in the list.
  static Key optionKey(AppThemeVariant variant) =>
      Key('theme-option-${variant.name}');

  static const double _cardWidth = 176;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final current = ref.watch(themeVariantProvider);
    // `action:pref-theme`: the driver and a screen reader find the choice by
    // its key.
    return withSemanticsId(
      actionIdOf(key),
      ArrowFocus(
        order: ArrowFocusOrder.reading,
        child: LayoutBuilder(
          builder: (context, box) => Wrap(
            spacing: DsSpace.lg,
            runSpacing: DsSpace.lg,
            children: [
              for (final v in AppThemeVariant.values)
                withSemanticsId(
                  'option:theme-${v.name}',
                  SizedBox(
                    key: optionKey(v),
                    // At least two in a line, also on a phone.
                    width: math.min(
                      _cardWidth,
                      (box.maxWidth - DsSpace.lg) / 2,
                    ),
                    child: Semantics(
                      inMutuallyExclusiveGroup: true,
                      checked: v == current,
                      child: LiftCard(
                        isSelected: v == current,
                        onTap: () => unawaited(
                          ref.read(themeVariantProvider.notifier).set(v),
                        ),
                        child: Column(
                          crossAxisAlignment: CrossAxisAlignment.stretch,
                          mainAxisSize: MainAxisSize.min,
                          children: [
                            _ThemeMiniature(v.spec),
                            Padding(
                              padding: const EdgeInsets.symmetric(
                                horizontal: DsSpace.lg,
                              ),
                              child: SizedBox(
                                height: DsSize.control,
                                child: _ThemeLine(
                                  variant: v,
                                  current: v == current,
                                ),
                              ),
                            ),
                          ],
                        ),
                      ),
                    ),
                  ),
                ),
            ],
          ),
        ),
      ),
    );
  }
}

/// The program in a theme, a few strokes of it: the menu with its selected
/// entry, the page with a title, the main button and a sheet of rows. Drawn in
/// the colours of [spec], not of the current theme.
class _ThemeMiniature extends StatelessWidget {
  const _ThemeMiniature(this.spec);

  final DsThemeSpec spec;

  static const double _height = 104;
  static const double _menu = 44;
  static const double _line = 5;

  @override
  Widget build(BuildContext context) {
    final colors = spec.colors;
    final scheme = spec.scheme;
    final corner = spec.shape.radiusCard / 2;
    return ExcludeSemantics(
      child: SizedBox(
        height: _height,
        child: DecoratedBox(
          decoration: colors.navSurface,
          child: Row(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              SizedBox(
                width: _menu,
                child: Padding(
                  padding: const EdgeInsets.symmetric(
                    horizontal: DsSpace.md,
                    vertical: DsSpace.lg,
                  ),
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    spacing: DsSpace.md,
                    children: [
                      _bar(colors.navBrand, 20),
                      const SizedBox(height: DsSpace.xs),
                      _bar(
                        colors.navSelectedBackground ??
                            colors.navSelectedBar ??
                            colors.navForeground,
                        _menu,
                        height: _line * 2,
                      ),
                      _bar(colors.navMuted, 22),
                      _bar(colors.navMuted, 18),
                      _bar(colors.navMuted, 24),
                    ],
                  ),
                ),
              ),
              Expanded(
                child: DecoratedBox(
                  decoration: BoxDecoration(
                    color: colors.page,
                    borderRadius: BorderRadiusDirectional.only(
                      topStart: Radius.circular(corner),
                      bottomStart: Radius.circular(corner),
                    ),
                  ),
                  child: Padding(
                    padding: const EdgeInsets.all(DsSpace.lg),
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.stretch,
                      spacing: DsSpace.md,
                      children: [
                        Row(
                          children: [
                            _bar(scheme.onSurface, 34),
                            const Spacer(),
                            _bar(
                              scheme.primary,
                              26,
                              height: _line * 2,
                              radius: spec.shape.radiusControl / 2,
                            ),
                          ],
                        ),
                        Expanded(
                          child: DecoratedBox(
                            decoration: BoxDecoration(
                              color: scheme.surface,
                              border: Border.all(color: scheme.outlineVariant),
                              borderRadius: BorderRadius.circular(corner),
                            ),
                            child: Padding(
                              padding: const EdgeInsets.all(DsSpace.md),
                              child: Column(
                                mainAxisAlignment:
                                    MainAxisAlignment.spaceEvenly,
                                children: [
                                  for (final (width, color) in [
                                    (30.0, scheme.onSurfaceVariant),
                                    (44.0, colors.debit),
                                    (24.0, colors.credit),
                                  ])
                                    Row(
                                      children: [
                                        _bar(scheme.outlineVariant, width),
                                        const Spacer(),
                                        _bar(color, 16),
                                      ],
                                    ),
                                ],
                              ),
                            ),
                          ),
                        ),
                      ],
                    ),
                  ),
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }

  static Widget _bar(
    Color color,
    double width, {
    double height = _line,
    double radius = DsRadius.bar,
  }) => DecoratedBox(
    decoration: BoxDecoration(
      color: color,
      borderRadius: BorderRadius.circular(radius),
    ),
    child: SizedBox(width: width, height: height),
  );
}

/// Shows the theme choice as a bottom sheet on a phone (a window on a tablet or
/// desktop), from «Тема» in `⋮` of the top bar: the [ThemePicker] list with the
/// current theme focused. A tap or Enter applies the theme and closes the
/// sheet; Esc closes it without changes.
Future<void> showThemeSheet(BuildContext context) => showAppDialog<void>(
  context,
  builder: (_) => const AppSheet(
    title: ThemePicker.label,
    semanticsId: 'theme',
    size: DialogSize.small,
    child: _ThemeList(),
  ),
);

class _ThemeList extends ConsumerWidget {
  const _ThemeList();

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final current = ref.watch(themeVariantProvider);
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        for (final v in AppThemeVariant.values)
          withSemanticsId(
            'option:theme-${v.name}',
            ListTile(
              key: ThemePicker.optionKey(v),
              autofocus: v == current,
              selected: v == current,
              onTap: () {
                unawaited(ref.read(themeVariantProvider.notifier).set(v));
                Navigator.of(context).pop();
              },
              title: _ThemeLine(variant: v, current: v == current),
            ),
          ),
      ],
    );
  }
}

/// A list entry: the name, with a check on the current one. A name that is the
/// word of the logo («virno») is drawn as the logo in one line, in the text
/// colour of the entry.
class _ThemeLine extends StatelessWidget {
  const _ThemeLine({required this.variant, required this.current});

  final AppThemeVariant variant;
  final bool current;

  @override
  Widget build(BuildContext context) => Row(
    children: [
      Expanded(
        child: variant.spec.labelAsWordmark
            ? Align(
                alignment: AlignmentDirectional.centerStart,
                child: BrandWordmark(label: variant.label),
              )
            : Text(
                variant.label,
                style: current ? DsText.body(context).strong : null,
              ),
      ),
      if (current) ...[
        const SizedBox(width: DsSpace.md),
        Icon(
          Icons.check,
          size: DsSize.iconMd,
          color: Theme.of(context).colorScheme.primary,
        ),
      ],
    ],
  );
}
