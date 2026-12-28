part of 'field_editor.dart';

class _BoolEditor extends StatelessWidget {
  const _BoolEditor({required this.editor, required this.readOnly});

  final FieldEditor editor;
  final bool readOnly;

  @override
  Widget build(BuildContext context) {
    return DsCheckboxField(
      besideFields: true,
      label: editor.meta.label,
      // A missing value means the field's default, which is how the server
      // reads a missing key (a card created before the flag existed keeps «Є
      // транспорт»). So the box shows what applies, and unchecking it is a
      // change that the form saves.
      value: (editor.value ?? editor.meta.defaultValue) == true,
      errorText: editor.errorText,
      helperText: DsReadView.of(context) ? null : editor.stateHint,
      autofocus: editor.autofocusNow(context),
      onChanged: readOnly
          ? null
          : (nv) => editor.onChanged(nv, null, commit: true),
    );
  }
}
