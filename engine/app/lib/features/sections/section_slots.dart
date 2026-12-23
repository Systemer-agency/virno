import 'package:material_ui/material_ui.dart';

import '../../core/format/period.dart';
import '../../core/modules/active_modules.dart';
import '../../core/modules/slot.dart';

/// How a page that offers a processor from the server's list of codes
/// (`processors` of «Закриття періоду») shows its button: [label] and [icon];
/// [id] is the action `action-<id>` among the page's actions, with the key
/// `Key(id)` (`action:<id>`) next to a step's diagnostics.
final class ProcessorButton {
  const ProcessorButton({
    required this.id,
    required this.label,
    required this.icon,
  });

  final String id;
  final String label;
  final IconData icon;
}

/// The screen a module draws for its processor: a module page in the shell
/// ([route], one of its `ClientModule.routes`), opened with `pushPage` over the
/// page it is opened from, so «←», Esc and Alt+← go back there (a section page,
/// «Закриття періоду» on the same step). A screen that shows data is a page,
/// not a dialog, so the slot has no other kind: a confirmation or short-input
/// dialog is opened by the page itself. [button] is how pages that offer the
/// processor as a button show it (without it, the page names the processor as
/// `meta.sections` does).
final class ProcessorScreen {
  const ProcessorScreen({required this.route, this.button});

  /// The address of the page without the month (`/assets/depreciation`):
  /// it shows the working period and follows its change.
  final String route;
  final ProcessorButton? button;

  /// The page's address for month [period] (`?period=YYYY-MM`: the month of a
  /// «Закриття періоду» step, or of a processor target with `onMonth`); the
  /// shell takes it as the working period (`shell/month_of_address.dart`).
  /// Without a period, it is [route]. Whoever opens the page decides whether it
  /// is for a month: a closing step is, a processor for its year («Перевірити
  /// собівартість») is not.
  String location({Period? period}) {
    if (period == null) return route;
    final uri = Uri.parse(route);
    return uri
        .replace(queryParameters: {...uri.queryParameters, 'period': '$period'})
        .toString();
  }
}

/// The processor screens that modules draw themselves:
/// `processorScreen.on(processorCode, …)` registers a module page. A processor
/// without one opens the generic `ProcessorPage`. Section pages and «Закриття
/// періоду» read it through [processorScreenOf].
const processorScreen = Slot<ProcessorScreen>('sections.processor');

/// The screen of processor [code] among [modules]; `null` if no module draws
/// it. Two screens for one processor are a client build error (a [StateError]),
/// not a case of «the first one wins».
ProcessorScreen? processorScreenOf(ActiveModules modules, String code) {
  final screens = modules.of(processorScreen, code);
  if (screens.length > 1) {
    throw StateError(
      'the processor $code has ${screens.length} screens of modules; one '
      'is allowed',
    );
  }
  return screens.firstOrNull;
}
