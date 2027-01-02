part of 'field_editor.dart';

class _EnumEditor extends StatelessWidget {
  const _EnumEditor({required this.editor, required this.readOnly});

  final FieldEditor editor;
  final bool readOnly;

  @override
  Widget build(BuildContext context) {
    final reading = DsReadView.of(context);
    final offered = editor.options;
    final disabled = editor.disabledOptions ?? const <String, String>{};
    final current = editor.value?.toString();
    final values = [
      for (final v in editor.meta.enumValues)
        if (offered == null ||
            offered.contains(v.value) ||
            v.value == current ||
            disabled.containsKey(v.value))
          v,
    ];
    final known = values.any((v) => v.value == current);
    // A disabled value shows why it is disabled, otherwise its own hint.
    final hints = {
      for (final v in values)
        if (disabled[v.value] case final r?)
          v.value: r
        else if (v.hint case final h? when h.isNotEmpty)
          v.value: h,
    };
    if (editor.enumAsRadio) {
      return DsRadioGroup<String>(
        key: ValueKey('enum:${editor.meta.name}'),
        value: known ? current : null,
        label: editor.meta.label.isEmpty ? null : editor.labelIn(context),
        errorText: editor.errorText,
        options: [
          for (final v in values)
            if (!disabled.containsKey(v.value) || v.value == current)
              DsRadioOption(v.value, v.label),
        ],
        onChanged: readOnly
            ? null
            : (v) => editor.onChanged(v, null, commit: true),
      );
    }
    return DsDropdownField<String>(
      key: ValueKey('enum:${editor.meta.name}'),
      value: known ? current : null,
      autofocus: editor.autofocusNow(context),
      focusNode: editor.focusNode,
      label: editor.labelIn(context),
      hint: reading ? null : editor.meta.hint,
      errorText: editor.errorText,
      helperText: reading ? null : editor.stateHint,
      optionHint: hints.isEmpty ? null : (v) => hints[v],
      items: [
        if (!editor.meta.required)
          const DropdownMenuItem<String>(value: null, child: Text('—')),
        for (final v in values)
          DropdownMenuItem(
            value: v.value,
            enabled: !disabled.containsKey(v.value),
            child: Text(v.label),
          ),
      ],
      onChanged: readOnly
          ? null
          : (v) => editor.onChanged(v, null, commit: true),
    );
  }
}
