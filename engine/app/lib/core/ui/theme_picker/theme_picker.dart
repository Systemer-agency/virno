import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../theme/theme_variant.dart';
import '../app_dialog/app_dialog.dart';
import '../ds/ds.dart';

/// The client's theme picker («Вибір теми»), a drop-down. The same list
/// everywhere: every theme in the registry ([AppThemeVariant.values]) by name,
/// with a check on the current one. No colour samples: a theme shows itself as
/// soon as it is chosen.
///
/// * [ThemePicker.field]: the field of «Налаштування інтерфейсу», the name of
///   the current theme with a drop-down arrow;
/// * [showThemeSheet]: the same list in a window (a bottom sheet on a phone),
///   from the «Тема» item of `⋮` in the top bar at any width.
///
/// The list opens on the current theme. Keyboard: Tab to the field, Enter
/// opens, ↓ / ↑ move, Enter chooses, Esc closes ([ArrowMenu]). A choice applies
/// immediately and is kept where the theme is kept ([themeVariantProvider],
/// `ui.theme` of this computer).
class ThemePicker extends ConsumerWidget {
  /// The field in the settings.
  const ThemePicker.field({super.key});

  /// The tooltip and the name of the choice.
  static const label = 'Тема';

  /// The key of [variant]'s entry in the list.
  static Key optionKey(AppThemeVariant variant) =>
      Key('theme-option-${variant.name}');

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final current = ref.watch(themeVariantProvider);
    void choose(AppThemeVariant v) =>
        unawaited(ref.read(themeVariantProvider.notifier).set(v));
    List<PopupMenuEntry<AppThemeVariant>> items(BuildContext _) => [
      ArrowMenu<AppThemeVariant>(
        initialValue: current,
        entries: [
          for (final v in AppThemeVariant.values)
            PopupMenuItem<AppThemeVariant>(
              key: optionKey(v),
              value: v,
              child: withSemanticsId(
                'option:theme-${v.name}',
                _ThemeLine(variant: v, current: v == current),
              ),
            ),
        ],
      ),
    ];
    // `action:pref-theme`: the driver and a screen reader find the choice
    // by its key.
    final id = actionIdOf(key);
    final scheme = Theme.of(context).colorScheme;
    return Align(
      alignment: AlignmentDirectional.centerStart,
      child: withSemanticsId(
        id,
        PopupMenuButton<AppThemeVariant>(
          tooltip: label,
          position: PopupMenuPosition.under,
          onSelected: choose,
          itemBuilder: items,
          child: Container(
            height: DsSize.control,
            padding: const EdgeInsets.symmetric(horizontal: DsSpace.md),
            decoration: ShapeDecoration(
              shape: RoundedRectangleBorder(
                borderRadius: BorderRadius.all(
                  Radius.circular(DsShape.of(context).radiusControl),
                ),
                side: BorderSide(color: scheme.outline),
              ),
            ),
            child: Row(
              mainAxisSize: MainAxisSize.min,
              children: [
                Text(current.label),
                const SizedBox(width: DsSpace.xs),
                Icon(
                  Icons.arrow_drop_down,
                  size: DsSize.dropdownIcon,
                  color: scheme.onSurfaceVariant,
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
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
/// word of the logo («chek chek») is drawn as the logo in one line, in the text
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
