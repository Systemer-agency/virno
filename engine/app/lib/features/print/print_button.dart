import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../../core/models/models.dart';
import '../../core/ui/actions/app_commands.dart';
import '../../core/ui/ds/ds.dart';
import '../../core/ui/input_mode/input_mode.dart';
import 'print_intent.dart';

/// Split button «Друк ▾»: the main part prints the default form (Ctrl+P), the
/// arrow opens the menu of all [forms] of the document or report.
///
/// A multilingual form (the model's `languages`) is listed in its default
/// language («Рахунок на оплату — Українська + English») and then once for each
/// of its other languages; the entry passes its language
/// ([PrintFormMeta.language]) to the print call.
///
/// On the web the menu also has «Зберегти PDF» (`<idPrefix>-save`, Ctrl+Alt+P;
/// the page binds the key, [saveShortcut]): it saves the default form as a file
/// under its name, because the viewer of a `blob:` tab saves under a name it
/// picks itself. Any other form is saved from the snack bar after it opens.
///
/// [extraItems] are appended to the menu after a divider (e.g. the on-screen
/// print of a report).
class PrintButton extends StatelessWidget {
  const PrintButton({
    super.key,
    required this.forms,
    required this.onPrint,
    this.label = 'Друк',
    this.icon = Icons.print_outlined,
    this.enabled = true,
    this.disabledReason,
    this.busy = false,
    this.extraItems = const [],
    this.idPrefix = 'print',
  });

  final List<PrintFormMeta> forms;

  /// Prints [form]; `null` is the default form.
  final void Function(PrintFormMeta? form) onPrint;
  final String label;
  final IconData icon;
  final bool enabled;

  /// Why the button is unavailable («Документ ще не записано»); the main part's
  /// tooltip shows it instead of the default form's name.
  final String? disabledReason;

  /// A print is being prepared: both parts are disabled, the icon spins.
  final bool busy;
  final List<Widget> extraItems;

  /// Key prefix: `<idPrefix>-default`, `<idPrefix>-menu`,
  /// `<idPrefix>-form-<code>`, `<idPrefix>-form-<code>-<language>` (the
  /// other languages of a multilingual form), `<idPrefix>-save`.
  final String idPrefix;

  /// The entries of the menu for [forms]: each form, and after a
  /// multilingual one the same form in each of its other languages.
  static List<PrintFormMeta> entriesOf(List<PrintFormMeta> forms) => [
    for (final f in forms) ...[
      f,
      if (f.languages.length > 1)
        for (final l in f.languages)
          if (l.value != f.language) f.inLanguage(l.value),
    ],
  ];

  /// The menu text of [entry]: the label of the form with its language.
  static String entryLabel(PrintFormMeta entry) {
    final language = entry.languageLabel;
    return language == null ? entry.label : '${entry.label} — $language';
  }

  static const shortcut = PrimaryActivator(LogicalKeyboardKey.keyP);

  /// «Зберегти PDF» (web): shown in the menu, bound by the page.
  static const saveShortcut = AppCommands.savePdf;

  @override
  Widget build(BuildContext context) {
    final defaultForm = PrintFormMeta.defaultOf(forms);
    final active = enabled && !busy;
    // A finger has no Ctrl+P, so the menu shows no keys in touch mode; the page
    // binds them anyway.
    final keys = InputModeScope.of(context) == InputMode.pointer;
    return SplitButton(
      mainKey: Key('$idPrefix-default'),
      menuKey: Key('$idPrefix-menu'),
      icon: icon,
      label: Text(label),
      busy: busy,
      tooltip: !enabled && disabledReason != null
          ? disabledReason
          : defaultForm == null
          ? 'Друковані форми недоступні'
          : AppCommands.withKey(context, entryLabel(defaultForm), shortcut),
      menuTooltip: 'Усі друковані форми',
      onPressed: enabled && defaultForm != null ? () => onPrint(null) : null,
      menuEnabled: enabled && (forms.isNotEmpty || extraItems.isNotEmpty),
      menuChildren: [
        for (final f in entriesOf(forms))
          MenuItemButton(
            key: Key(
              forms.any((base) => identical(base, f))
                  ? '$idPrefix-form-${f.code}'
                  : '$idPrefix-form-${f.code}-${f.language}',
            ),
            leadingIcon: const Icon(Icons.picture_as_pdf_outlined),
            shortcut: keys && identical(f, defaultForm) ? shortcut : null,
            onPressed: active ? () => onPrint(f) : null,
            child: Text(
              entryLabel(f),
              style: identical(f, defaultForm)
                  ? const TextStyle(fontWeight: DsFontWeight.strong)
                  : null,
            ),
          ),
        if (offerPdfSave && defaultForm != null) ...[
          const Divider(),
          MenuItemButton(
            key: Key('$idPrefix-save'),
            leadingIcon: const Icon(Icons.download_outlined),
            // Writes the key the way the rest of the program does (the menu's
            // own label would be «Alt+Ctrl+P»).
            trailingIcon: keys
                ? Text(
                    AppCommands.hint(saveShortcut),
                    key: Key('$idPrefix-save-key'),
                    style: TextStyle(
                      color: Theme.of(context).colorScheme.onSurfaceVariant,
                    ),
                  )
                : null,
            onPressed: active
                ? () => PrintIntent.saving(() => onPrint(null))
                : null,
            child: Text(
              entriesOf(forms).length > 1
                  ? 'Зберегти PDF: ${entryLabel(defaultForm)}'
                  : 'Зберегти PDF',
            ),
          ),
        ],
        if (forms.isNotEmpty && extraItems.isNotEmpty) const Divider(),
        ...extraItems,
      ],
    );
  }
}
