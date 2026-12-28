/// «Повідомити про проблему» everywhere: the root of the app keeps a
/// [RepaintBoundary] for the screenshot, the global shortcut Ctrl+Shift+B (in
/// the shell, on the login screen and over any dialog) and, while a dialog is
/// open, the bug button over its barrier, where the top bar's button is.
library;

import 'dart:async';
import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/foundation.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../core/diagnostics/client_diagnostics.dart';
import '../../core/models/meta.dart';
import '../../core/providers.dart';
import '../../core/ui/actions/app_commands.dart';
import '../../core/ui/app_dialog/app_dialog.dart';
import '../../core/ui/ds/ds.dart';
import '../../core/ui/error_view/error_view.dart';
import '../../core/ui/url_opener.dart';
import '../../shell/router.dart';
import '../auth/auth_controller.dart';
import '../../core/modules/active_modules.dart';
import '../support_desk/desk.dart';
import 'bug_report_context.dart';
import 'bug_report_slots.dart';
import 'bug_report_dialog/bug_report_dialog.dart';

/// What the login screen says instead of «Повідомити про проблему», and what
/// Ctrl+Shift+B shows there, when the server accepts a report only after login
/// (a network server: `auth.status.get` `bugReportWithoutLogin: false`).
const reportAfterLoginText =
    'Повідомити про проблему можна після входу в базу. Не вдається '
    'увійти — зверніться до адміністратора бази.';

/// Whether the build takes no reports itself (`system.info.get`
/// `bugReports: false`; the open build names no report repository). «Повідомити
/// про проблему» then opens the public issues page, which needs no login, so
/// the login screen offers it too.
final reportsOffProvider = Provider<bool>(
  (ref) => ref.watch(systemInfoProvider).value?.bugReports == false,
);

/// The boundary of the whole app: what the screenshot shows.
final appBoundaryKey = GlobalKey(debugLabel: 'app-screenshot');

/// The maximum screenshot width in pixels: a 4K screen stays sharp, and a wider
/// one (a large window at a high device pixel ratio) is scaled down to this
/// width.
const double maxScreenshotWidth = 3840;

/// Takes a screenshot of the app as PNG (`null` if none). Tests override it.
typedef ScreenshotTaker = Future<Uint8List?> Function();

final screenshotTakerProvider = Provider<ScreenshotTaker>(
  (ref) =>
      () => captureBoundary(appBoundaryKey),
);

/// The pixel size of a screenshot of a [logical]-sized boundary on a view with
/// [devicePixelRatio]: the boundary's physical size, scaled down to [maxWidth]
/// if wider (keeping the aspect ratio).
({int width, int height}) screenshotSize(
  Size logical,
  double devicePixelRatio, {
  double maxWidth = maxScreenshotWidth,
}) {
  final width = (logical.width * devicePixelRatio).ceil();
  final height = (logical.height * devicePixelRatio).ceil();
  if (width <= maxWidth) return (width: width, height: height);
  final scale = maxWidth / width;
  return (
    width: maxWidth.floor(),
    height: math.max(1, (height * scale).round()),
  );
}

/// A PNG of the whole boundary of [key] (the whole window for [appBoundaryKey])
/// at its view's device pixel ratio, at most [maxScreenshotWidth] wide. Works
/// on the web (CanvasKit, skwasm) and on Linux.
///
/// The boundary is always rendered at the device pixel ratio: at a smaller
/// `pixelRatio` the web engine returns an image of the window's physical size
/// with the app drawn in its top-left corner and the rest blank. A narrower
/// screenshot is instead drawn from that image by a picture of the target size.
Future<Uint8List?> captureBoundary(
  GlobalKey key, {
  double maxWidth = maxScreenshotWidth,
}) async {
  final context = key.currentContext;
  final boundary = context?.findRenderObject();
  if (context == null || boundary is! RenderRepaintBoundary) return null;
  final images = <ui.Image>[];
  try {
    final size = boundary.size;
    if (size.isEmpty) return null;
    final dpr = View.of(context).devicePixelRatio;
    final full = await boundary.toImage(pixelRatio: dpr);
    images.add(full);
    final target = screenshotSize(size, dpr, maxWidth: maxWidth);
    var image = full;
    if (full.width != target.width || full.height != target.height) {
      image = await _scaled(full, target.width, target.height);
      images.add(image);
    }
    final data = await image.toByteData(format: ui.ImageByteFormat.png);
    return data?.buffer.asUint8List();
  } on Object catch (e) {
    ClientDiagnostics.instance.recordError('screenshot', '$e');
    return null;
  } finally {
    for (final i in images) {
      i.dispose();
    }
  }
}

/// [image] stretched to [width] × [height].
Future<ui.Image> _scaled(ui.Image image, int width, int height) async {
  final recorder = ui.PictureRecorder();
  final dst = Rect.fromLTWH(0, 0, width.toDouble(), height.toDouble());
  Canvas(recorder, dst).drawImageRect(
    image,
    Rect.fromLTWH(0, 0, image.width.toDouble(), image.height.toDouble()),
    dst,
    Paint()..filterQuality = FilterQuality.medium,
  );
  final picture = recorder.endRecording();
  try {
    return await picture.toImage(width, height);
  } finally {
    picture.dispose();
  }
}

/// The issues page if the server takes no reports (`bugReports: false`; empty
/// if it names none); `null` if it takes them or has not said (an older server,
/// no response yet: the usual dialog).
Future<String?> _reportsOff(WidgetRef ref) async {
  final info = await ref
      .read(systemInfoProvider.future)
      .then<SystemInfo?>((i) => i, onError: (Object _) => null);
  if (info == null || info.bugReports) return null;
  return info.issuesUrl ?? '';
}

/// Opens the public issues page in the browser (if it cannot be opened, the
/// address stays in the snack for copying).
Future<void> _openIssues(
  BuildContext context,
  WidgetRef ref,
  String page,
) async {
  if (page.isEmpty) {
    showInfoSnack(context, reportsOffText);
    return;
  }
  final ok = await ref.read(urlOpenerProvider)(page);
  if (!ok && context.mounted) {
    showErrorSnack(
      context,
      UserError(
        'Не вдалося відкрити сторінку $page. Скопіюйте адресу й опишіть '
        'проблему там.',
      ),
    );
  }
}

/// Whether the report is being opened or is open: a second Ctrl+Shift+B does
/// not stack another one, and the button over dialogs hides. One per
/// `ProviderScope`.
final _gateProvider = Provider<ValueNotifier<bool>>((ref) {
  final busy = ValueNotifier(false);
  ref.onDispose(busy.dispose);
  return busy;
});

/// What «Повідомити про проблему» says when the build takes no reports and
/// names no issues page (never the case with a server of this version).
const reportsOffText =
    'Ця збірка програми не надсилає повідомлень про проблему.';

/// Takes the screenshot, collects the context and opens the dialog over
/// [context] (a context under the app's navigator). When the server does not
/// accept a report now (before login on a network server,
/// [AuthState.reportAccepted]), it shows only the explanation rather than a
/// dialog whose «Надіслати» would always get 1007. When the build takes no
/// reports at all (the open build names no report repository: `system.info.get`
/// `bugReports: false`), it opens the public issues page it names (`issuesUrl`)
/// in the browser, with no dialog; a signed-in person of a server with a
/// support page gets «Підтримка» instead ([SupportDesk]), and still the issues
/// page if «Підтримка» does not open. A server that takes reports keeps the
/// dialog in either case: only it carries the screenshot and the diagnostics.
Future<void> openBugReport(BuildContext context, WidgetRef ref) async {
  if (await _reportsOff(ref) case final page?) {
    if (!context.mounted) return;
    if (ref.read(supportPageProvider) != null) {
      await ref
          .read(supportDeskProvider)
          .open(
            context,
            onFailed: () async {
              if (context.mounted) await _openIssues(context, ref, page);
            },
          );
    } else {
      await _openIssues(context, ref, page);
    }
    return;
  }
  if (!context.mounted) return;
  if (!ref.read(authProvider).reportAccepted) {
    showInfoSnack(context, reportAfterLoginText);
    return;
  }
  final gate = ref.read(_gateProvider);
  if (gate.value) return;
  gate.value = true;
  try {
    // Before the dialog: the screenshot shows the problem, not the form.
    // Never of a secret on the screen (the token of an agent just issued).
    final diagnostics = ref.read(clientDiagnosticsProvider);
    // Asks for what modules add (the assistant) now, while the screenshot is
    // taken.
    final parts = askSections(
      ref,
      ref.read(activeModulesProvider).of(bugReportSections),
    );
    final secret = diagnostics.secretShown;
    final reason = diagnostics.secretReason;
    final shot = secret ? null : await ref.read(screenshotTakerProvider)();
    if (!context.mounted) return;
    final client = collectBugReportContext(context, ref);
    final info = ref.read(systemInfoProvider.exists)
        ? ref.read(systemInfoProvider).value
        : null;
    final collected = withSections(client, await parts);
    if (!context.mounted) return;
    await showAppDialog<void>(
      context,
      // A page that changes under the dialog (a push from the server)
      // must not take the typed text away.
      pageBound: false,
      builder: (_) => BugReportDialog(
        screenshot: shot,
        collected: collected,
        secretShown: secret,
        secretReason: reason,
        relay: info?.bugReportsRelay ?? false,
        email: info?.bugReportEmail,
      ),
    );
  } finally {
    gate.value = false;
  }
}

/// The bug button of the top bar or of the login card: the button over a
/// dialog's barrier is drawn at its position ([BugReportScope]). The last one
/// mounted gives the position.
///
/// The position is measured rather than followed through a `LayerLink`: the
/// tooltip of the button over the dialog lies in the overlay of
/// [BugReportScope], where the paint transform of a
/// `CompositedTransformFollower` cannot be computed (the framework would assert
/// the moment the tooltip appeared under the mouse).
class BugReportAnchor extends StatefulWidget {
  const BugReportAnchor({super.key, required this.child});

  final Widget child;

  /// The anchor's position in the window (`null` if there is none).
  static final ValueListenable<Rect?> current = _current;
  static final _current = ValueNotifier<Rect?>(null);

  @override
  State<BugReportAnchor> createState() => _BugReportAnchorState();
}

class _BugReportAnchorState extends State<BugReportAnchor> {
  Rect? _rect;

  @override
  void initState() {
    super.initState();
    // A banner over the bar moves the button without a new layout of it.
    DialogHost.addOpeningListener(_onOpening);
  }

  @override
  void dispose() {
    DialogHost.removeOpeningListener(_onOpening);
    final mine = _rect;
    WidgetsBinding.instance
      ..addPostFrameCallback((_) {
        if (BugReportAnchor._current.value == mine) {
          BugReportAnchor._current.value = null;
        }
      })
      ..scheduleFrame();
    super.dispose();
  }

  void _onOpening(BuildContext _) => _measure();

  /// After the layout, as [DialogHost.openCount]: the root listens to it.
  void _measure() {
    if (!mounted) return;
    final box = context.findRenderObject();
    if (box is! RenderBox || !box.hasSize || !box.attached) return;
    final rect = box.localToGlobal(Offset.zero) & box.size;
    _rect = rect;
    if (BugReportAnchor._current.value != rect) {
      BugReportAnchor._current.value = rect;
    }
  }

  @override
  Widget build(BuildContext context) {
    WidgetsBinding.instance.addPostFrameCallback((_) => _measure());
    return widget.child;
  }
}

/// The root of the app (`MaterialApp.builder`): the screenshot boundary and
/// Ctrl+Shift+B.
class BugReportScope extends ConsumerStatefulWidget {
  const BugReportScope({super.key, required this.child});

  final Widget child;

  /// The report shortcut.
  static const activator = SingleActivator(
    LogicalKeyboardKey.keyB,
    control: true,
    shift: true,
  );

  @override
  ConsumerState<BugReportScope> createState() => _BugReportScopeState();
}

class _BugReportScopeState extends ConsumerState<BugReportScope> {
  @override
  void initState() {
    super.initState();
    // Uses a keyboard handler, not a `Shortcuts` widget, so it works wherever
    // the focus is (a field, a dialog, the login screen, nothing focused) and a
    // dialog's own shortcuts cannot swallow it.
    HardwareKeyboard.instance.addHandler(_onKey);
  }

  @override
  void dispose() {
    HardwareKeyboard.instance.removeHandler(_onKey);
    super.dispose();
  }

  bool _onKey(KeyEvent event) {
    if (event is! KeyDownEvent ||
        !BugReportScope.activator.accepts(event, HardwareKeyboard.instance)) {
      return false;
    }
    return _open();
  }

  /// Opens the report over the app's navigator (over any dialog).
  bool _open() {
    final navigator = ref
        .read(routerProvider)
        .routerDelegate
        .navigatorKey
        .currentContext;
    if (navigator == null) return false;
    unawaited(openBugReport(navigator, ref));
    return true;
  }

  /// The layer above the navigator, outside the screenshot. A dialog's barrier
  /// covers the bug button of the top bar, so while a dialog is open (and no
  /// report is), the same button is put over it: still available to a click or
  /// tap, but dimmed like the rest of the page ([_UnderScrim]). Its own
  /// `Overlay` gives the tooltip a place.
  late final _layer = OverlayEntry(
    builder: (context) => ListenableBuilder(
      listenable: Listenable.merge([
        DialogHost.openCount,
        DialogHost.topFill,
        BugReportAnchor.current,
        ref.read(_gateProvider),
      ]),
      builder: (context, _) {
        if (DialogHost.openCount.value == 0 ||
            ref.read(_gateProvider).value ||
            // There is no report before login where the server takes none (the
            // issues page of a build without reports needs no login).
            !(ref.read(authProvider).reportAccepted ||
                ref.read(reportsOffProvider))) {
          return const SizedBox.shrink();
        }
        final place = BugReportAnchor.current.value;
        // Kept out of the Tab order: it is outside the dialog, so Tab from the
        // last control of a modal dialog would go to it and the dialog would
        // take the focus back onto nothing, losing one Tab on every round. The
        // mouse, a tap, a screen reader and Ctrl+Shift+B still reach it.
        final button = _UnderScrim(
          // If no dimmed button of the top bar shows through it (there is none,
          // as on the login screen without its card, or it is hidden under the
          // opaque page on top, such as a phone page or a full-size window), it
          // stays lit, in the strip the header keeps for it.
          alone:
              place == null ||
              DialogHost.topFill.value == DialogHost.openCount.value,
          child: ToolbarIconButton(
            key: const Key('dialog-bug-report-button'),
            tooltip: AppCommands.withKey(
              context,
              'Повідомити про проблему',
              BugReportScope.activator,
            ),
            icon: DsIcons.bug,
            // Kept out of the Tab order: it is outside the dialog, so Tab from
            // the last control of a modal dialog would go to it and the dialog
            // would take the focus back onto nothing, losing one Tab on every
            // round. The mouse, a tap, a screen reader and Ctrl+Shift+B still
            // reach it.
            inTabOrder: false,
            onPressed: _open,
          ),
        );
        return Stack(
          children: [
            if (place != null)
              Positioned.fromRect(rect: place, child: button)
            else
              // No top bar (the login screen without its card): the corner.
              Positioned(top: 4, right: 4, child: button),
          ],
        );
      },
    ),
  );

  @override
  Widget build(BuildContext context) => Stack(
    children: [
      Positioned.fill(
        child: RepaintBoundary(key: appBoundaryKey, child: widget.child),
      ),
      Positioned.fill(child: Overlay(initialEntries: [_layer])),
    ],
  );
}

/// The rule for buttons over overlays («Кнопки над діалогом»): the page under a
/// dialog, a menu of a dialog or a bottom sheet is dimmed as a whole, including
/// «Повідомити про проблему», which does not shine over the scrim. Its copy
/// over the scrim is transparent (the dimmed button of the top bar shows
/// through it) and still takes a click or a tap and shows its tooltip; under
/// the mouse it lights up in the surface color, so the user sees it can be
/// pressed. Only the buttons of module panels (the assistant) stay lit over a
/// dialog. With system animations off it lights up immediately.
class _UnderScrim extends StatefulWidget {
  const _UnderScrim({required this.child, this.alone = false});

  final Widget child;

  /// Nothing dimmed shows through it, so it is always lit.
  final bool alone;

  /// The key of its veil (tests check how lit it is).
  static const veilKey = Key('dialog-bug-report-veil');

  @override
  State<_UnderScrim> createState() => _UnderScrimState();
}

class _UnderScrimState extends State<_UnderScrim> {
  bool _lit = false;

  void _light(bool lit) {
    if (lit != _lit) setState(() => _lit = lit);
  }

  @override
  Widget build(BuildContext context) => MouseRegion(
    onEnter: (_) => _light(true),
    onExit: (_) => _light(false),
    child: AnimatedOpacity(
      // Dimmed, it is still a button for the driver and a screen reader.
      alwaysIncludeSemantics: true,
      key: _UnderScrim.veilKey,
      opacity: _lit || widget.alone ? 1 : 0,
      duration: DsMotion.of(
        context,
        _lit ? DsDuration.highlightIn : DsDuration.dialogClose,
      ),
      curve: _lit ? DsMotion.enter : DsMotion.exit,
      child: DecoratedBox(
        decoration: BoxDecoration(
          color: Theme.of(context).colorScheme.surface,
          shape: BoxShape.circle,
        ),
        child: widget.child,
      ),
    ),
  );
}
