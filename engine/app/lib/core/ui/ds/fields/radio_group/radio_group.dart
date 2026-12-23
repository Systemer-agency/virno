import 'package:material_ui/material_ui.dart';

import '../../semantics_id.dart';
import '../../tokens/ds_text.dart';
import '../../tokens/ds_tokens.dart';
import '../checkbox_field/checkbox_field.dart';

/// One variant of a [DsRadioGroup].
class DsRadioOption<T> {
  const DsRadioOption(this.value, this.label, {this.key});

  final T value;
  final String label;

  /// Key of the variant's tile (tests tap it).
  final Key? key;
}

/// A choice of one of a few options, all visible together, one under another
/// (the kind of entity in the setup wizard): for a choice where the user should
/// see every option before deciding. A longer or secondary list is a
/// `DsDropdownField`.
///
/// Keyboard: the group is one Tab stop, on the chosen option or on the first
/// one while nothing is chosen. ↑ / ↓ move the choice to the previous / next
/// option, Space chooses the focused one, and Enter goes to the next field, as
/// in every form field. The Tab stop comes from the traversal policy
/// (`RadioGroup`), not from a flag on the focus nodes, so code that moves the
/// focus into a form itself asks the policy for the first node
/// (`firstTraversalNode`).
///
/// Semantics: an option is `option:<value>` ([optionIdOf]); the group itself
/// gets `field:<name>` from the `FieldEditor` that shows it.
class DsRadioGroup<T> extends StatelessWidget {
  const DsRadioGroup({
    super.key,
    required this.options,
    required this.value,
    required this.onChanged,
    this.label,
    this.errorText,
  });

  final List<DsRadioOption<T>> options;

  /// The chosen option, or `null` if none yet.
  final T? value;

  /// `null` makes the group read-only.
  final ValueChanged<T>? onChanged;

  /// A caption above the options. If `null` or empty there is none, and the
  /// page or step names the choice.
  final String? label;
  final String? errorText;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final change = onChanged;
    final label = this.label;
    final error = errorText;
    return Shortcuts(
      shortcuts: DsCheckboxField.enterMovesOn,
      child: RadioGroup<T>(
        groupValue: value,
        onChanged: (v) {
          if (v != null) change?.call(v);
        },
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            if (label != null && label.isNotEmpty)
              Padding(
                padding: const EdgeInsets.only(bottom: DsSpace.xs),
                child: Text(
                  label,
                  style: DsText.caption(context)
                      .copyWith(color: scheme.onSurfaceVariant),
                ),
              ),
            for (final o in options)
              RadioListTile<T>(
                key: o.key,
                value: o.value,
                enabled: change != null,
                // The identifier goes inside the tile, which merges its
                // semantics, so the node `option:<value>` is the radio button
                // itself: it reports whether it is chosen and takes the focus.
                title: Semantics(
                  identifier: optionIdOf(o.value),
                  child: Text(o.label),
                ),
                contentPadding: EdgeInsets.zero,
              ),
            if (error != null && error.isNotEmpty)
              Padding(
                padding: const EdgeInsets.only(top: DsSpace.xs),
                child: Text(
                  error,
                  style: DsText.caption(context).copyWith(color: scheme.error),
                ),
              ),
          ],
        ),
      ),
    );
  }
}
