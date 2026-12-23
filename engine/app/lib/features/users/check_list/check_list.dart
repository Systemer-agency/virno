import 'package:material_ui/material_ui.dart';

import '../../../core/ui/ds/ds.dart';

/// An item of a [CheckList]: a role, a brick of a role.
class CheckListItem {
  const CheckListItem(this.code, this.label, {this.hint, this.group = ''});

  final String code;
  final String label;

  /// The tooltip: the item's description, what it grants.
  final String? hint;

  /// The heading the item appears under; items of one group are consecutive.
  final String group;
}

/// A list of checkboxes for choosing several items: a user's roles, or what a
/// role consists of. Tab moves from box to box, Space toggles a box, Enter
/// moves to the next box. The boxes flow into columns of [itemWidth] across the
/// available width; [onChanged] receives the chosen codes in the order of
/// [items]; `null` makes the list read-only.
///
/// Semantics: a box is `option:<code>`, the list is `field:<name>`.
class CheckList extends StatelessWidget {
  const CheckList({
    super.key,
    required this.name,
    required this.items,
    required this.selected,
    this.onChanged,
    this.itemWidth = 280,
    this.errorText,
    this.autofocus = false,
  });

  final String name;
  final List<CheckListItem> items;
  final Set<String> selected;
  final ValueChanged<List<String>>? onChanged;
  final double itemWidth;
  final String? errorText;

  /// The first box takes the focus.
  final bool autofocus;

  void _toggle(String code, bool on) {
    final changed = onChanged;
    if (changed == null) return;
    final next = {...selected};
    if (on) {
      next.add(code);
    } else {
      next.remove(code);
    }
    changed([
      for (final i in items)
        if (next.contains(i.code)) i.code,
    ]);
  }

  @override
  Widget build(BuildContext context) {
    final groups = <String, List<CheckListItem>>{};
    for (final i in items) {
      (groups[i.group] ??= []).add(i);
    }
    final first = items.firstOrNull?.code;
    return withSemanticsId(
      'field:$name',
      Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        mainAxisSize: MainAxisSize.min,
        children: [
          if (errorText case final error?)
            Padding(
              padding: const EdgeInsets.only(bottom: DsSpace.sm),
              child: Text(
                key: Key('$name-error'),
                error,
                style: DsText.caption(context)
                    .copyWith(color: Theme.of(context).colorScheme.error),
              ),
            ),
          for (final MapEntry(key: group, value: list) in groups.entries) ...[
            if (group.isNotEmpty)
              Padding(
                padding: const EdgeInsets.only(
                  top: DsSpace.md,
                  bottom: DsSpace.xs,
                ),
                child: Text(group, style: DsText.strong(context)),
              ),
            Wrap(
              spacing: DsSpace.lg,
              children: [
                for (final item in list)
                  SizedBox(
                    width: itemWidth,
                    child: withSemanticsId(
                      'option:${item.code}',
                      _box(item, autofocus: autofocus && item.code == first),
                    ),
                  ),
              ],
            ),
          ],
        ],
      ),
    );
  }

  Widget _box(CheckListItem item, {required bool autofocus}) {
    final box = DsCheckboxField(
      key: Key('$name-${item.code}'),
      label: item.label,
      value: selected.contains(item.code),
      autofocus: autofocus,
      onChanged: onChanged == null ? null : (v) => _toggle(item.code, v),
    );
    final hint = item.hint;
    return hint == null || hint.isEmpty
        ? box
        : Tooltip(message: hint, excludeFromSemantics: true, child: box);
  }
}
