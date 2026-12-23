import 'package:material_ui/material_ui.dart';

import '../../tokens/ds_tokens.dart';
import '../field_style.dart';

/// A choice inside a grid row (dense variant of `DsDropdownField`): no box,
/// the row is the box; same text as every field.
class DsInlineDropdown<T> extends StatelessWidget {
  const DsInlineDropdown({
    super.key,
    required this.items,
    required this.onChanged,
    this.value,
  });

  final List<DropdownMenuItem<T>> items;
  final ValueChanged<T?>? onChanged;
  final T? value;

  /// Whether a value can be chosen ([onChanged] is set). A plain `bool`,
  /// so code that does not know [T] (a test harness) can read it.
  bool get isEnabled => onChanged != null;

  @override
  Widget build(BuildContext context) => DropdownButton<T>(
    value: value,
    items: items,
    onChanged: onChanged,
    isDense: true,
    isExpanded: true,
    style: DsFieldStyle.textOf(context),
    iconSize: DsSize.dropdownIcon,
    underline: const SizedBox.shrink(),
  );
}
