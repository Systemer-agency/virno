/// The panel that shows the support page over the program.
///
/// The page belongs to another origin and stays in a frame, so no script of the
/// support service runs beside the session token of the program. On the web the
/// panel is DOM over the canvas (`desk_panel_web.dart`): a frame cannot be drawn
/// inside the canvas. The native build has no frame (`desk_panel_io.dart`) and
/// opens the page in the browser.
library;

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../core/ui/ds/themes/ds_theme_spec.dart';
import 'desk_panel_io.dart' if (dart.library.js_interop) 'desk_panel_web.dart';

/// The words of the panel's own bar.
const supportTitle = 'Підтримка';
const supportCloseText = 'Закрити підтримку';

/// What it says while the page is loading, and instead of one that does not
/// start.
const supportWaitText = 'Відкриваємо підтримку…';
const supportSilentText = 'Підтримка поки не відповідає.';
const supportTabText = 'Відкрити сторінку підтримки в новій вкладці';
const supportRetryText = 'Спробувати ще раз';

/// What the page may do in its frame, as in the chat of the website
/// (`site/public/js/chat.js`): run, keep its own storage, open tabs, give files.
/// It may not lead the program's tab elsewhere (`allow-top-navigation`), say to
/// a copy of the login page. `allow-same-origin` leaves it the origin of its
/// own, never that of the program.
const supportSandbox =
    'allow-scripts allow-same-origin allow-forms allow-popups '
    'allow-popups-to-escape-sandbox allow-downloads';

/// The colours and the corners of the panel's own bar, from the theme of the
/// program.
class DeskPanelLook {
  DeskPanelLook.of(DsThemeSpec theme)
    : dark = theme.brightness == Brightness.dark,
      surface = theme.colors.overlay,
      ink = theme.scheme.onSurface,
      muted = theme.scheme.onSurfaceVariant,
      line = theme.scheme.outlineVariant,
      hover = theme.scheme.surfaceContainerHighest,
      focus = theme.colors.focusRing,
      radius = theme.shape.radiusControl;

  final bool dark;
  final Color surface;
  final Color ink;
  final Color muted;
  final Color line;
  final Color hover;
  final Color focus;

  /// Of a button.
  final double radius;
}

abstract class DeskPanel {
  const DeskPanel();

  /// Whether this client can show the page inside itself; `false` for the
  /// native build.
  bool get embeds;

  /// Whether the page is loaded, shown or hidden.
  bool get alive;

  /// Whether the person sees it.
  bool get shown;

  /// Loads [address] in the panel, instead of what is there, and shows it, with
  /// the words of [wait] until there is something to see.
  /// [onLeft] runs when the user gives the keyboard back to the program: closes
  /// the panel or presses beside it. [onMessage] gets every message of the page
  /// and of nobody else.
  void open(
    String address,
    DeskPanelLook look, {
    required VoidCallback onLeft,
    required ValueChanged<Object?> onMessage,
  });

  /// Shows the page again as it was left: the talk goes on.
  void show();

  /// Hides the page and gives the keyboard back to the program.
  void close();

  /// Hides the page because something else of the program takes its place: the
  /// keyboard goes where the program puts it, `onLeft` does not run.
  void hide();

  /// Says that the support is being opened, instead of the page.
  void wait();

  /// Says, instead of the page, that it does not answer: a screen reader reads
  /// it, a link opens [page] in a tab, a button runs [onRetry]. [page] is the address
  /// without a signature: a tab stays in the history of the browser.
  void warn(Uri page, {required VoidCallback onRetry});

  /// Shows the page instead of the words of [wait] or [warn].
  void unwarn();

  /// Paints the bar in the colours of another theme and tells the page whether
  /// it is dark: the page is not loaded again, a letter may be half typed there.
  void paint(DeskPanelLook look);

  /// Takes the page away with everything typed in it.
  void destroy();
}

/// [DeskPanel] of this platform; tests override it with a fake.
final deskPanelProvider = Provider<DeskPanel>((ref) => platformDeskPanel());
