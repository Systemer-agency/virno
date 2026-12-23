import 'package:material_ui/material_ui.dart';

import '../../../core/models/meta.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/form_builder/form_builder.dart';

/// The one or two fields of a step, one under another: Enter goes to the next
/// field, and in the last one moves on to the next step ([onSubmit]), because a
/// step of the first start is a question, not a form. Each field is its own
/// [FormBuilder], so only the last one is under [EnterSubmits].
class FirstRunFields extends StatelessWidget {
  const FirstRunFields({
    super.key,
    required this.model,
    required this.fields,
    required this.formOf,
    required this.onSubmit,
  });

  final FormModel model;
  final List<FieldMeta> fields;

  /// The key of a field's form, by which the wizard sets the focus.
  final GlobalKey<FormBuilderState> Function(String field) formOf;

  /// Enter in the last field.
  final VoidCallback onSubmit;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: model,
    builder: (context, _) => Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: DsForm.gap,
      children: [
        for (final f in fields)
          if (identical(f, fields.last))
            EnterSubmits(onSubmit: onSubmit, child: _form(f))
          else
            _form(f),
      ],
    ),
  );

  Widget _form(FieldMeta field) => FormBuilder(
    key: formOf(field.name),
    fields: [field],
    values: model.values,
    errors: model.errors,
    onChanged: model.set,
  );
}
