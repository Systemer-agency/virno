import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../core/ui/app_dialog/app_dialog.dart';
import '../../core/ui/ds/ds.dart';
import '../../core/format/formatters.dart';
import '../../core/models/meta.dart';
import '../../core/models/report_variant.dart';
import '../../core/ui/async_view/async_view.dart';
import '../../core/ui/error_view/error_view.dart';
import '../../core/ui/form_builder/form_builder.dart';
import 'param_variants.dart';
import '../../core/ui/unsaved_guard/unsaved_guard.dart';

/// Asks for a variant name. Returns `(name, withInterval)` or `null`.
Future<(String, bool)?> showSaveVariantDialog(
  BuildContext context, {
  required List<String> existing,
}) => showAppDialog<(String, bool)>(
  context,
  builder: (context) => _SaveVariantDialog(existing: existing),
);

const _nameField = FieldMeta(
  name: 'name',
  label: 'Назва варіанта',
  kind: FieldKind.string,
  required: true,
  constraints: FieldConstraints(maxLength: 80),
);
const _intervalField = FieldMeta(
  name: 'withInterval',
  label: 'Зберегти також період звіту',
  kind: FieldKind.bool_,
  hint: 'Без позначки варіант застосовується до поточного періоду',
);

/// The fields are a [FormBuilder] on a [FormModel]; not a `FormDialog`:
/// the main button follows the name («Зберегти» / «Замінити»), which a
/// `FormDialog` cannot.
class _SaveVariantDialog extends StatefulWidget {
  const _SaveVariantDialog({required this.existing});

  final List<String> existing;

  @override
  State<_SaveVariantDialog> createState() => _SaveVariantDialogState();
}

class _SaveVariantDialogState extends State<_SaveVariantDialog> {
  final _model = FormModel(
    fields: const [_nameField, _intervalField],
    initial: const {'withInterval': false},
  );

  @override
  void dispose() {
    _model.dispose();
    super.dispose();
  }

  String get _trimmed => (_model.values['name']?.toString() ?? '').trim();

  bool get _replaces {
    final key = _trimmed.toLowerCase();
    return widget.existing.any((n) => n.trim().toLowerCase() == key);
  }

  /// «Зберегти» gave the name: the dialog closes without a question.
  bool _given = false;

  void _submit() {
    if (_trimmed.isEmpty) return;
    _given = true;
    Navigator.of(context)
        .pop((_trimmed, _model.values['withInterval'] == true));
  }

  @override
  Widget build(BuildContext context) {
    return ListenableBuilder(
      listenable: _model,
      builder: (context, _) => UnsavedGuard(
        // A typed but unsaved name asks for confirmation before Esc drops it.
        dirty: () => !_given && _trimmed.isNotEmpty,
        changes: _model,
        save: () async {
          _submit();
          return true;
        },
        discard: () {},
        title: 'Закрити без збереження варіанта?',
        message: 'Назву варіанта введено, а варіант не збережено.',
        child: AppDialog(
          key: const Key('variant-save-dialog'),
          title: 'Зберегти варіант параметрів',
          size: DialogSize.small,
          primary: DialogPrimary.button(
            key: const Key('variant-save-confirm'),
            onPressed: _trimmed.isEmpty ? null : _submit,
            label: Text(_replaces ? 'Замінити' : 'Зберегти'),
          ),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              FormBuilder(
                fields: const [_nameField, _intervalField],
                values: _model.values,
                autofocus: 'name',
                onChanged: _model.set,
              ),
              if (_replaces)
                Text(
                  'Варіант з такою назвою буде замінено',
                  key: const Key('variant-replaces'),
                  style: DsText.caption(context),
                ),
              Text(
                'Організація у варіанті не зберігається: він діє для '
                'вибраної організації.',
                style: DsText.caption(context),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

/// Lists the variants of [code] with «Використовувати за замовчуванням»
/// (personal), history with «Відновити», and removal (a variant in the database
/// is marked deleted, a local one is forgotten).
Future<void> showManageVariantsDialog(
  BuildContext context, {
  required String code,
}) => showAppDialog<void>(
  context,
  builder: (_) => _ManageVariantsDialog(code: code),
);

class _ManageVariantsDialog extends ConsumerWidget {
  const _ManageVariantsDialog({required this.code});

  final String code;

  Future<void> _guard(BuildContext context, Future<void> Function() f) async {
    try {
      await f();
    } on Object catch (e) {
      if (context.mounted) showErrorSnack(context, e);
    }
  }

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final state = ref.watch(paramVariantsProvider(code));
    final actions = ParamVariantsActions(ref, code);
    final variants = state.value?.items ?? const <ParamVariant>[];
    return AppDialog(
      key: const Key('variant-manage-dialog'),
      title: 'Збережені варіанти',
      size: DialogSize.medium,
      dismiss: DialogDismiss.close,
      scrollable: false,
      child: state.isLoading && !state.hasValue
          ? const CompactLoading()
          : variants.isEmpty
          ? const Text('Збережених варіантів немає')
          : ListView(
              shrinkWrap: true,
              children: [
                for (final v in variants)
                  ListTile(
                    key: Key('variant-row-${v.name}'),
                    title: Text(v.name),
                    subtitle: Text(
                      [
                        if (v.isDefault) 'типовий',
                        if (!v.onServer)
                          v.withInterval
                              ? 'З періодом звіту'
                              : 'Для поточного періоду',
                        if (v.onServer) 'спільний для бази',
                      ].join(' · '),
                    ),
                    trailing: Row(
                      mainAxisSize: MainAxisSize.min,
                      children: [
                        if (v.onServer)
                          ToolbarIconButton(
                            key: Key('variant-default-${v.name}'),
                            tooltip: v.isDefault
                                ? 'Не використовувати як типовий'
                                : 'Використовувати як типовий',
                            icon: v.isDefault
                                ? Icons.push_pin
                                : Icons.push_pin_outlined,
                            onPressed: () => _guard(
                              context,
                              () => actions.setDefault(v.isDefault ? null : v),
                            ),
                          ),
                        if (v.onServer)
                          ToolbarIconButton(
                            key: Key('variant-history-${v.name}'),
                            tooltip: 'Історія змін',
                            icon: Icons.history,
                            onPressed: () => _guard(
                              context,
                              () => showVariantHistoryDialog(
                                context,
                                actions: actions,
                                variant: v,
                              ),
                            ),
                          ),
                        ToolbarIconButton(
                          key: Key('variant-delete-${v.name}'),
                          tooltip: v.onServer
                              ? 'Позначити на вилучення'
                              : 'Вилучити варіант',
                          onPressed: () =>
                              _guard(context, () => actions.delete(v)),
                          icon: Icons.delete_outline,
                        ),
                      ],
                    ),
                  ),
              ],
            ),
    );
  }
}

/// The versions of a variant (newest first) with «Відновити».
Future<void> showVariantHistoryDialog(
  BuildContext context, {
  required ParamVariantsActions actions,
  required ParamVariant variant,
}) async {
  final versions = await actions.history(variant);
  if (!context.mounted) return;
  final picked = await showAppDialog<VariantVersion>(
    context,
    builder: (dialog) => AppDialog(
      key: const Key('variant-history-dialog'),
      title: 'Історія варіанта «${variant.name}»',
      size: DialogSize.medium,
      dismiss: DialogDismiss.close,
      scrollable: false,
      child: ListView(
        shrinkWrap: true,
        children: [
          for (final (i, v) in versions.indexed)
            ListTile(
              key: Key('variant-version-${v.version}'),
              title: Text('Версія ${v.version}: ${v.actionLabel}'),
              subtitle: Text(
                [Fmt.dateTime(v.changedAt), ?v.changedByName].join(' · '),
              ),
              trailing: i == 0
                  ? const Text('поточна')
                  : TextButton(
                      key: Key('variant-restore-${v.version}'),
                      onPressed: () => Navigator.of(dialog).pop(v),
                      child: const Text('Відновити'),
                    ),
            ),
        ],
      ),
    ),
  );
  if (picked == null || !context.mounted) return;
  await actions.restore(variant, picked);
  if (context.mounted) {
    showInfoSnack(
      context,
      'Відновлено версію ${picked.version} як нову версію варіанта',
    );
  }
}
