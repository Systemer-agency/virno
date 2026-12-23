import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../core/modules/active_modules.dart';
import '../../core/modules/slot.dart';
import 'regforms_models.dart';

/// What a module's panel on a regulated form package receives: the
/// organization, the form and its period, the document the form is made for
/// (`null` for a period form) and how to switch the package to «Звітний новий»
/// ([switchToNewReport], which does nothing if the package is locked or the
/// form has no such state).
final class RegformContext {
  const RegformContext({
    required this.org,
    required this.form,
    required this.period,
    required this.switchToNewReport,
    this.docId,
  });

  final String org;
  final RegForm form;
  final RegPeriod period;
  final String? docId;
  final VoidCallback switchToNewReport;
}

/// What a module adds to the package of its form: a strip above the package's
/// actions, after the server's notes ([banner]; `null` if this package has
/// none), and what it requests again once «Завантажити XML» has recorded the
/// file in the journal ([afterExport]).
final class RegformPanel {
  const RegformPanel({this.banner, this.afterExport});

  final Widget? Function(RegformContext ctx)? banner;
  final void Function(WidgetRef ref, RegformContext ctx)? afterExport;
}

/// Module panels on a regulated form package: `regformPanel.on(form.module, …)`
/// registers one for the forms of one module (`RegForm.module`, `vat` for the
/// VAT return). The package panel reads [regformPanelsOf] and imports no
/// module.
const regformPanel = Slot<RegformPanel>('regforms.panel');

/// The panels of [modules] for the forms of [module], in the order of the
/// modules (`lib/modules.dart`).
List<RegformPanel> regformPanelsOf(ActiveModules modules, String module) =>
    modules.of(regformPanel, module);
