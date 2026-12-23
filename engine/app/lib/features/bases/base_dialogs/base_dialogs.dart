import 'package:material_ui/material_ui.dart';

import '../../../core/models/meta.dart';
import '../../../core/rpc/rpc_exception.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/form_builder/form_builder.dart';
import '../../../core/ui/form_dialog/form_dialog.dart';
import '../../../core/validation/form_validation.dart';
import '../../../core/validation/validation_errors.dart';
import '../bases_api.dart';

const _confirmName = FieldMeta(
  name: 'confirmName',
  label: 'Назва бази',
  kind: FieldKind.string,
);

/// A dangerous action confirmed by typing the database name: the action button
/// is enabled only when the input matches ([confirmMatchesName]). Returns the
/// typed text or `null`.
///
/// The field is a [FormBuilder] on a [FormModel] inside the dialog, so the
/// button reacts to every typed character, which a `FormDialog` does not do.
/// Enter in the field confirms once the name matches.
class ConfirmByNameDialog extends StatefulWidget {
  const ConfirmByNameDialog({
    super.key,
    required this.title,
    required this.name,
    required this.action,
    this.message = const [],
    this.extra,
  });

  final String title;

  /// Name to type.
  final String name;
  final String action;
  final List<String> message;

  /// Extra options shown above the name field (the reset mode).
  final Widget? extra;

  @override
  State<ConfirmByNameDialog> createState() => _ConfirmByNameDialogState();
}

class _ConfirmByNameDialogState extends State<ConfirmByNameDialog> {
  final _model = FormModel(fields: const [_confirmName]);
  final _form = GlobalKey<FormBuilderState>();

  @override
  void dispose() {
    _model.dispose();
    super.dispose();
  }

  String get _typed => _model.values[_confirmName.name]?.toString() ?? '';

  bool get _matches => confirmMatchesName(_typed, widget.name);

  void _confirm() {
    if (_matches) Navigator.of(context).pop(_typed);
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: _model,
    // Enter and Ctrl+Enter in the field confirm once the name matches.
    builder: (context, _) => FocusTraversalGroup(
      policy: OrderedTraversalPolicy(),
      child: AppDialog(
        key: const Key('confirm-by-name-dialog'),
        title: widget.title,
        icon: Icons.warning_amber_rounded,
        iconTone: StatusTone.error,
        primary: DialogPrimary.dangerous(
          order: 2,
          typedConfirmation: true,
          key: const Key('confirm-action'),
          onPressed: _matches ? _confirm : null,
          label: Text(widget.action),
        ),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            for (final m in widget.message) ...[
              Text(m),
              const SizedBox(height: DsSpace.md),
            ],
            ?widget.extra,
            const SizedBox(height: DsSpace.md),
            // Comes after the field: Tab reaches «Копіювати», which copies the
            // name to the clipboard and returns focus to the field, ready for
            // Ctrl+V, Enter.
            FocusTraversalOrder(
              order: const NumericFocusOrder(1.5),
              child: confirmBaseNamePhrase(
                widget.name,
                onCopied: () =>
                    _form.currentState?.focusField(_confirmName.name),
              ),
            ),
            const SizedBox(height: DsSpace.md),
            FocusTraversalOrder(
              order: const NumericFocusOrder(1),
              // The typed name is the confirmation: Enter in the field confirms
              // once it matches; before that, Enter does nothing and the focus
              // stays in the field.
              child: EnterSubmits(
                onSubmit: _confirm,
                child: FormBuilder(
                  key: _form,
                  fields: const [_confirmName],
                  values: _model.values,
                  autofocus: _confirmName.name,
                  onChanged: _model.set,
                ),
              ),
            ),
          ],
        ),
      ),
    ),
  );
}

/// The database name to retype in a confirmation (delete, restore from a
/// backup, reset): sample text to select and «Копіювати» ([DsConfirmPhrase]).
/// [onCopied] lets the dialog return focus to its name field.
Widget confirmBaseNamePhrase(String name, {VoidCallback? onCopied}) =>
    DsConfirmPhrase(
      lead: 'Щоб підтвердити, введіть назву бази:',
      phrase: name,
      copiedMessage: 'Назву скопійовано',
      onCopied: onCopied,
    );

const _baseName = FieldMeta(
  name: 'name',
  label: 'Назва',
  kind: FieldKind.string,
);

/// Asks for a database name (new database, rename, copy) in a [showFormDialog]
/// and returns the trimmed name. A name in [taken] (the other databases) is
/// rejected under the field before the server is asked ([checkBaseName]).
Future<String?> showBaseNameDialog(
  BuildContext context, {
  required String title,
  String initial = '',
  String action = 'Готово',
  Iterable<String> taken = const [],
}) => showFormDialog<String>(
  context,
  id: 'base-name',
  title: title,
  fields: const [_baseName],
  initial: {'name': initial},
  saveLabel: action,
  size: DialogSize.small,
  save: (values) async =>
      checkBaseName(values['name']?.toString() ?? '', taken: taken),
);

/// Maximum length of a database name, in characters (the server's
/// `registry::MAX_NAME_CHARS`; «Назва — до 100 символів» in 19-admin.md).
const maxBaseNameChars = 100;

/// The key for comparing database names, like the server's `registry::name_key`: surrounding spaces trimmed, inner runs of spaces collapsed, lowercase. «  моя   ТЕСТОВА тов » and «Моя тестова ТОВ» are the same name.
String baseNameKey(String name) =>
    name.trim().split(RegExp(r'\s+')).join(' ').toLowerCase();

/// The database names in [registry] (none if there is no registry).
List<String> baseNames(BaseRegistry? registry) => [
  for (final b in registry?.bases ?? const <BaseInfo>[]) b.name,
];

/// Whether [name] is among [taken], compared by [baseNameKey].
bool baseNameTaken(String name, Iterable<String> taken) {
  final key = baseNameKey(name);
  return taken.any((t) => baseNameKey(t) == key);
}

/// Returns the first of [wanted], «[wanted] (2)», «(3)» … that no database in
/// [taken] has, so a suggested name never collides with an earlier database of
/// the same template (the first run must not propose a «Демо: …» name that an
/// older database already has and then reject it).
String uniqueBaseName(String wanted, Iterable<String> taken) {
  final name = wanted.trim();
  if (!baseNameTaken(name, taken)) return name;
  for (var n = 2; ; n++) {
    final candidate = '$name ($n)';
    if (!baseNameTaken(candidate, taken)) return candidate;
  }
}

/// The name offered for a demo database of [template]: «Демо: ТОВ «Приклад
/// Трейд» (торгівля)», numbered if a database in [taken] already has it.
String demoBaseName(DemoTemplate template, Iterable<String> taken) =>
    uniqueBaseName('Демо: ${template.label}', taken);

/// The text under the database name field when the server rejected the name
/// (`infobase.create` / `copy` / `rename`: 1001 on «name», «… уже є»).
String? serverBaseNameError(Object error) =>
    ValidationErrors.of(error).fieldMessage('name');

/// Returns the trimmed database name, or a client-side 1001 with the message
/// under [field]. The database gets the name the user typed; an empty field
/// takes [suggested] (the name offered by the template, shown as the field's
/// hint) if there is one. A name in [taken] is rejected with the server's text:
/// «База з назвою «…» уже є».
String checkBaseName(
  String typed, {
  Iterable<String> taken = const [],
  String? suggested,
  String field = 'name',
}) {
  final v = typed.trim().isEmpty ? (suggested ?? '').trim() : typed.trim();
  final message = v.isEmpty
      ? 'Вкажіть назву бази'
      : v.length > maxBaseNameChars
      ? 'Назва — не довше $maxBaseNameChars символів'
      : baseNameTaken(v, taken)
      ? 'База з назвою «$v» уже є. Оберіть іншу назву'
      : null;
  if (message != null) {
    throw clientValidationError([FieldMessage(field: field, message: message)]);
  }
  return v;
}

/// Template and year chooser of the reset dialog: every template from
/// `infobase.template.list` as a tile with its description (templates of
/// modules that are not ready yet are inactive, with the reason), then the demo
/// year (the current year is never offered).
///
/// With [volume] (the «Нова база» dialog), a template that offers a database
/// with volume gets «Обсяг даних» first: «Повний» is several years up to
/// yesterday, with no year to choose; «Короткий приклад» is the story of the
/// chosen year.
///
/// With [useImage] `false`, the database is seeded live regardless of what
/// ships with the program (used for the reset: `infobase.reset` never copies a
/// prebuilt image), so «Повний» never promises «Готова база є в програмі».
class DemoTemplatePicker extends StatelessWidget {
  const DemoTemplatePicker({
    super.key,
    required this.templates,
    required this.template,
    required this.year,
    required this.onChanged,
    this.volume,
    this.onVolumeChanged,
    this.useImage = true,
  });

  final List<DemoTemplate> templates;
  final String? template;
  final int? year;
  final void Function(String template, int? year) onChanged;

  /// The chosen volume; `null` if the volume is not offered (the story only).
  final DemoVolume? volume;
  final ValueChanged<DemoVolume>? onVolumeChanged;

  /// Whether the program's prebuilt database may be copied (for a new
  /// database).
  final bool useImage;

  /// Why no template can be chosen, when all of them share one reason (the
  /// server has no reference data): it is shown once above the cards.
  static String? commonRefusal(List<DemoTemplate> templates) {
    final reasons = {for (final t in templates) t.available ? null : t.reason};
    return reasons.length == 1 ? reasons.single : null;
  }

  /// The volume that a database of [t] gets with [chosen]: the short example if
  /// [t] offers no volume.
  static DemoVolume effectiveVolume(DemoTemplate? t, DemoVolume? chosen) =>
      chosen == null || t?.volume == null ? DemoVolume.off : chosen;

  @override
  Widget build(BuildContext context) {
    final selected = templates.where((t) => t.code == template).firstOrNull;
    final refusal = commonRefusal(templates);
    return Column(
      key: const Key('demo-template'),
      crossAxisAlignment: CrossAxisAlignment.stretch,
      mainAxisSize: MainAxisSize.min,
      children: [
        if (refusal != null)
          Padding(
            padding: const EdgeInsets.only(bottom: DsSpace.sm),
            child: NoticeBanner(
              key: const Key('demo-templates-refusal'),
              tone: StatusTone.warning,
              text: refusal,
            ),
          ),
        // The tiles form one choice with a single Tab stop on the chosen tile:
        // ↑ / ↓ choose the previous / next selectable tile, Space chooses too,
        // and Enter moves to the next field. Without this, Tab would walk the
        // tiles by card geometry and a template could be chosen only with the
        // mouse.
        Shortcuts(
          shortcuts: DsCheckboxField.enterMovesOn,
          child: RadioGroup<String>(
            groupValue: template,
            onChanged: (code) {
              final t = templates.where((t) => t.code == code).firstOrNull;
              if (t != null && t.available) onChanged(t.code, t.initialYear);
            },
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              mainAxisSize: MainAxisSize.min,
              children: [
                for (final t in templates)
                  Padding(
                    padding: const EdgeInsets.only(bottom: 8),
                    child: _TemplateTile(
                      template: t,
                      selected: t.code == template,
                      showsReason: refusal == null,
                      onTap: t.available
                          ? () => onChanged(t.code, t.initialYear)
                          : null,
                    ),
                  ),
              ],
            ),
          ),
        ),
        DemoDataOptions(
          template: selected,
          year: year,
          volume: volume,
          useImage: useImage,
          onVolumeChanged: onVolumeChanged,
          onYearChanged: (y) {
            if (template case final code?) onChanged(code, y);
          },
        ),
      ],
    );
  }
}

/// How much of a demo company a database gets: «Обсяг даних» for a template
/// that offers a database with volume, otherwise (and for the short example)
/// «Рік демо-даних», each with what the database will hold. Shown under the
/// templates of [DemoTemplatePicker]; «Більше налаштувань» of the first start
/// shows it alone.
class DemoDataOptions extends StatelessWidget {
  const DemoDataOptions({
    super.key,
    required this.template,
    required this.year,
    required this.onYearChanged,
    this.volume,
    this.onVolumeChanged,
    this.useImage = true,
  });

  /// The chosen template; if `null` or unavailable, there is nothing to choose.
  final DemoTemplate? template;
  final int? year;
  final ValueChanged<int?> onYearChanged;

  /// The chosen volume; `null`: the volume is not offered.
  final DemoVolume? volume;
  final ValueChanged<DemoVolume>? onVolumeChanged;

  /// Whether the program's prebuilt database may be copied (for a new
  /// database).
  final bool useImage;

  @override
  Widget build(BuildContext context) {
    final selected = template;
    final years = selected?.years ?? const <int>[];
    final offer = selected?.volume;
    final showVolume =
        volume != null &&
        selected != null &&
        selected.available &&
        offer != null;
    final full = showVolume && volume == DemoVolume.full;
    final small = Theme.of(context).textTheme.bodySmall;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      mainAxisSize: MainAxisSize.min,
      children: [
        if (showVolume)
          Padding(
            padding: const EdgeInsets.only(bottom: DsSpace.sm),
            child: DsRadioGroup<DemoVolume>(
              key: const Key('demo-volume'),
              label: 'Обсяг даних',
              value: volume,
              onChanged: onVolumeChanged,
              options: const [
                DsRadioOption(
                  DemoVolume.full,
                  'Повний (кілька років, тисячі документів)',
                  key: Key('demo-volume-full'),
                ),
                DsRadioOption(
                  DemoVolume.off,
                  'Короткий приклад',
                  key: Key('demo-volume-short'),
                ),
              ],
            ),
          ),
        if (full)
          Text(
            [
              if (offer.label.isNotEmpty) offer.label,
              offer.image && useImage
                  ? 'Готова база є в програмі: дозаповнюються лише останні '
                        'місяці.'
                  : 'Місяці заповнюються по черзі, це займе кілька хвилин; '
                        'перерване заповнення можна продовжити.',
            ].join('. '),
            key: const Key('demo-volume-label'),
            style: small,
          ),
        if (selected != null && selected.available && !full)
          Align(
            alignment: Alignment.centerLeft,
            child: SizedBox(
              key: ValueKey('demo-year-${selected.code}'),
              width: 160,
              child: DsDropdownField<int>(
                key: const Key('demo-year'),
                value: years.contains(year) ? year : null,
                label: 'Рік демо-даних',
                items: [
                  for (final y in years)
                    DropdownMenuItem(value: y, child: Text('$y')),
                ],
                onChanged: onYearChanged,
              ),
            ),
          ),
        if (selected != null && selected.available && !full)
          if (selected.periodOf(year)?.label case final label?
              when label.isNotEmpty)
            Padding(
              padding: const EdgeInsets.only(top: 6),
              child: Text(
                label,
                key: const Key('demo-year-period'),
                style: small,
              ),
            ),
      ],
    );
  }
}

/// A template of [DemoTemplatePicker]: a card with a radio button for the
/// choice. The radio button (in the picker's `RadioGroup`) takes focus and the
/// card shows it with a thicker frame; a click anywhere on the card chooses the
/// template. Semantics: the `option:<code>` node ([optionIdOf]) is the radio
/// button with the template's name and description.
class _TemplateTile extends StatefulWidget {
  const _TemplateTile({
    required this.template,
    required this.selected,
    required this.showsReason,
    required this.onTap,
  });

  final DemoTemplate template;
  final bool selected;

  /// `false` if the reason is shown above the cards for all of them.
  final bool showsReason;

  /// `null` if the template is not available.
  final VoidCallback? onTap;

  @override
  State<_TemplateTile> createState() => _TemplateTileState();
}

class _TemplateTileState extends State<_TemplateTile> {
  bool _focused = false;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final t = widget.template;
    final selected = widget.selected;
    final scheme = theme.colorScheme;
    final enabled = widget.onTap != null;
    final muted = enabled
        ? null
        : scheme.onSurfaceVariant.withValues(alpha: 0.7);
    final radius = BorderRadius.circular(DsShape.of(context).radiusDialog);
    return Semantics(
      identifier: optionIdOf(t.code),
      container: true,
      selected: selected,
      enabled: enabled,
      child: Material(
        color: selected ? scheme.secondaryContainer : scheme.surface,
        shape: RoundedRectangleBorder(
          borderRadius: radius,
          side: BorderSide(
            color: selected || _focused
                ? scheme.primary
                : scheme.outlineVariant,
            width: _focused ? 2 : 1,
          ),
        ),
        child: InkWell(
          key: Key('demo-template-${t.code}'),
          borderRadius: radius,
          // The radio button is the stop of the keyboard, not the card.
          canRequestFocus: false,
          onTap: widget.onTap,
          child: Padding(
            padding: const EdgeInsets.all(10),
            child: Row(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                SizedBox.square(
                  dimension: 20,
                  child: Focus(
                    canRequestFocus: false,
                    skipTraversal: true,
                    onFocusChange: (f) => setState(() => _focused = f),
                    child: Radio<String>(
                      value: t.code,
                      enabled: enabled,
                      materialTapTargetSize: MaterialTapTargetSize.shrinkWrap,
                      visualDensity: const VisualDensity(
                        horizontal: VisualDensity.minimumDensity,
                        vertical: VisualDensity.minimumDensity,
                      ),
                    ),
                  ),
                ),
                const SizedBox(width: 10),
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Text(
                        t.label,
                        style: DsText.strong(context).copyWith(color: muted),
                      ),
                      if (t.description.isNotEmpty)
                        Text(
                          t.description,
                          style: theme.textTheme.bodySmall?.copyWith(
                            color: muted,
                          ),
                        ),
                      if (!enabled && widget.showsReason)
                        Padding(
                          padding: const EdgeInsets.only(top: 4),
                          child: Text(
                            t.reason ?? 'Буде в наступній версії',
                            style: theme.textTheme.labelSmall?.copyWith(
                              color: scheme.tertiary,
                            ),
                          ),
                        ),
                    ],
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}
