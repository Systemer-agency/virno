import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/foundation.dart';
import 'package:flutter/scheduler.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../actions/page_back_keys/back_history.dart';
import '../actions/page_back_keys/back_layers.dart';
import '../date_picker/date_picker.dart';
import '../editor_pause.dart';
import '../ds/buttons/button_style.dart';
import '../ds/dialogs/dialog_transition/dialog_transition.dart';
import '../ds/dialogs/dialog_style.dart';
import '../ds/tokens/ds_tokens.dart';
import '../page_frame/page_frame.dart';
import '../typed_ahead.dart' show TypedIntoField;

/// The only way the app opens a dialog.
///
/// Every dialog, picker, confirmation and date picker of the client goes
/// through [showAppDialog] / [showAppDatePicker]; nothing else in `lib/` calls
/// `showDialog`, `showGeneralDialog` or `showDatePicker`
/// (test/architecture/dialog_seam_test.dart). So this one place decides how
/// dialogs are presented: an overlay inside the window today, a separate native
/// window later.

/// How dialogs are presented.
enum DialogPresentation {
  /// A modal route over the page, inside the app window: the web client and
  /// the desktop client today.
  overlay,

  /// A native window per dialog (Flutter windowing: `WindowManager`,
  /// `DialogWindowController`). Available in the SDK on the `master`
  /// channel only, behind the `windowing` feature flag and an `@internal`
  /// API; enabling it needs the window branch of [DialogHost].
  window,
}

/// Selects the [DialogPresentation] for the whole app. It stays
/// [DialogPresentation.overlay] until Flutter windowing reaches stable.
const DialogPresentation appDialogPresentation = DialogPresentation.overlay;

/// Opens a dialog built by [builder] and returns what it pops.
///
/// [pageBound] (the default): the dialog belongs to the page under it and
/// closes with `null` when that page changes ([ClosesWithPage]), because a
/// picker must not write its choice into a form that is gone. Pass `false` for
/// a dialog that asks about leaving the page itself (its answer decides whether
/// the page changes).
///
/// The content of [builder] must be self-contained: everything it shows comes
/// from its parameters and from Riverpod providers, never from widgets of the
/// page that opened it (a native window does not inherit them).
///
/// [motion]: the content animates itself on its route's animation
/// (`ModalRoute.of(context).animation`), which runs forward for
/// [DialogMotion.open] and back for [DialogMotion.close]. The route adds no
/// separate fade; the barrier still fades. It is meant for content that enters
/// the way something else does (a module's panel over a dialog slides in as in
/// the shell, `ShellDockArea`). `null` means the standard motion of every
/// dialog.
///
/// [backLayer]: in a browser the dialog is a layer over the page
/// ([BackLayers], at any width), so browser «Назад», however it is pressed,
/// closes the dialog as Esc does (a dialog with a result gets `null`, a
/// cancel), not the page under it. `false` is for a question about leaving the
/// page (`showUnsavedChangesDialog`): it answers the navigation that asked it,
/// so «назад» belongs to that navigation.
Future<T?> showAppDialog<T>(
  BuildContext context, {
  required WidgetBuilder builder,
  bool pageBound = true,
  bool barrierDismissible = true,
  Color? barrierColor,
  String? barrierLabel,
  bool useRootNavigator = true,
  RouteSettings? routeSettings,
  DialogMotion? motion,
  bool backLayer = true,
}) => _show<T>(
  context,
  builder: builder,
  motion: motion,
  pageBound: pageBound,
  barrierDismissible: barrierDismissible,
  barrierColor: barrierColor,
  barrierLabel: barrierLabel,
  useRootNavigator: useRootNavigator,
  routeSettings: routeSettings,
  backLayer: backLayer,
);

/// Opens a card built by [builder] (a catalog item created or opened from a
/// field of another form) and returns what it pops.
///
/// Cards form a cascade: the root of the content is an `AppCard` (title, size,
/// buttons), and the seam gives it the [CardPlacement] (the page and the cards
/// it was opened from), so each level sits a step down and to the right of the
/// one under it, with the path in its header. A click beside a card never
/// closes it, since it holds typed data; Esc and «Скасувати» do, after the
/// card's question. In a native window ([DialogPresentation.window]) the level
/// is the window, the path is its title and the step is its offset from the
/// parent.
Future<T?> showAppCard<T>(
  BuildContext context, {
  required WidgetBuilder builder,
  bool pageBound = true,
}) => _show<T>(
  context,
  builder: builder,
  pageBound: pageBound,
  barrierDismissible: false,
  card: true,
);

/// The route durations of a dialog whose content animates itself
/// ([showAppDialog]'s `motion`).
typedef DialogMotion = ({Duration open, Duration close});

Future<T?> _show<T>(
  BuildContext context, {
  required WidgetBuilder builder,
  DialogMotion? motion,
  required bool pageBound,
  required bool barrierDismissible,
  Color? barrierColor,
  String? barrierLabel,
  bool useRootNavigator = true,
  RouteSettings? routeSettings,
  bool card = false,
  bool backLayer = true,
}) {
  // The current state of the text field the keyboard is leaving for the dialog.
  final caret = _CaretBack.capture();
  for (final listener in [...DialogHost._opening]) {
    listener(context);
  }
  final themes = InheritedTheme.capture(
    from: context,
    to: Navigator.of(context, rootNavigator: useRootNavigator).context,
  );
  // The bar and the side panel colour their text buttons for their dark ground;
  // a dialog opened from there is on its own.
  final buttons = DsButtonStyle.belowNav(context);
  // The dialog's layer in the stack and the chain it was opened from (read
  // once, when it opens). The whole stack shares one scrim.
  final layer = DialogHost.openCount.value + 1;
  final chain = _chainFrom(context);
  final navigator = Navigator.of(context, rootNavigator: useRootNavigator);
  final scrim =
      barrierColor ??
      _barrierOf(layer) ??
      Theme.of(context).dialogTheme.barrierColor;
  Widget host(BuildContext _) => DialogHost(
    themes: themes,
    pageBound: pageBound,
    layer: layer,
    chain: chain,
    card: card,
    child: buttons == null
        ? Builder(builder: builder)
        : TextButtonTheme(
            data: buttons,
            child: Builder(builder: builder),
          ),
  );
  Future<T?> push(ModalRoute<T> route) {
    final popped = navigator.push<T>(route);
    if (backLayer) _layerOf(route, navigator);
    // What is typed right away, after the click or the key that opened the
    // dialog, belongs to its text field, which takes the keyboard a frame or
    // more later.
    TypedIntoField.dialog(route);
    if (caret != null) unawaited(route.popped.whenComplete(caret.watch));
    return popped;
  }

  if (motion != null) {
    return push(
      _OwnMotionRoute<T>(
        motion: motion,
        barrierDismissible: barrierDismissible,
        barrierColor:
            scrim ??
            // The scrim of `showDialog` (black 54 %) in the colour of the
            // theme.
            Theme.of(context).colorScheme.scrim.withValues(alpha: 0.54),
        barrierLabel:
            barrierLabel ??
            MaterialLocalizations.of(context).modalBarrierDismissLabel,
        settings: routeSettings,
        pageBuilder: (context, _, _) => host(context),
      ),
    );
  }
  // Without a separate scrim, the route uses the default one, the scrim of
  // `showDialog`.
  return push(
    scrim == null
        ? _AppDialogRoute<T>(
            context: context,
            builder: host,
            motion: _motionOf(context),
            barrierDismissible: barrierDismissible,
            barrierLabel: barrierLabel,
            settings: routeSettings,
          )
        : _AppDialogRoute<T>(
            context: context,
            builder: host,
            motion: _motionOf(context),
            barrierColor: scrim,
            barrierDismissible: barrierDismissible,
            barrierLabel: barrierLabel,
            settings: routeSettings,
          ),
  );
}

/// Restores the caret and selection when the keyboard returns from a dialog to
/// the text field it left («Повернення з діалогу чи палітри в поле»). The
/// navigator refocuses the field when the dialog closes, and a single-line
/// field on the web and desktop selects all its text on every focus
/// (`EditableText.selectAllOnFocus`), so the next key would replace what was
/// typed (Ctrl+K and then Esc from a field with text). Selecting everything on
/// entry is meant for a move by a key (Tab, Enter) or the form's own autofocus,
/// not for a return. A field whose text the dialog changed (a picker wrote its
/// choice) is left as its own code sets it.
final class _CaretBack {
  _CaretBack._(this.field, this.kept);

  /// The text field that has the keyboard now, or `null`.
  static _CaretBack? capture() {
    final focus = FocusManager.instance.primaryFocus;
    final edit = EditorPause.editableOf(focus);
    if (focus == null ||
        edit == null ||
        !edit.mounted ||
        !identical(edit.widget.focusNode, focus)) {
      return null;
    }
    return _CaretBack._(focus, edit.textEditingValue);
  }

  final FocusNode field;
  final TextEditingValue kept;

  /// The dialog is closed: once the focus is back in [field], its caret
  /// and selection are put back; the focus going elsewhere first ends it.
  void watch() {
    if (field.hasPrimaryFocus) {
      scheduleMicrotask(_restore);
      return;
    }
    late final VoidCallback listener;
    listener = () {
      final now = FocusManager.instance.primaryFocus;
      if (now == null || now is FocusScopeNode) return;
      FocusManager.instance.removeListener(listener);
      // After the field has selected all of itself.
      if (identical(now, field)) scheduleMicrotask(_restore);
    };
    FocusManager.instance.addListener(listener);
  }

  void _restore() {
    if (!field.hasPrimaryFocus) return;
    final edit = EditorPause.editableOf(field);
    if (edit == null || !edit.mounted) return;
    final now = edit.textEditingValue;
    if (now.text != kept.text ||
        !kept.selection.isValid ||
        kept.selection.end > now.text.length ||
        now.selection == kept.selection) {
      return;
    }
    edit.widget.controller.selection = kept.selection;
  }
}

/// Makes [route], a dialog just pushed on [navigator], a layer over the page
/// ([BackLayers]) while it is open, in a browser, where «назад» walks the
/// browser history. The rule is the same at every width («є сенс мати спільну
/// логіку»), whether a desktop window, a phone page or a dialog over a module's
/// panel: browser «Назад» closes the top dialog first, following the order in
/// which they were opened. «Назад» pops the top route as Esc does (the dialog
/// with `null`, a menu over it first). A dialog that asks before closing
/// (`PopScope` of a card with unsaved changes) stays a layer and gets its entry
/// back. The layer closes with the route, whether it is popped or removed with
/// its page.
///
/// A build with its own window (Linux, Windows) has no browser history, so
/// there is no layer: the system «назад» (`popRoute`) closes the dialog through
/// the navigator, as Esc does.
void _layerOf(Route<Object?> route, NavigatorState navigator) {
  if (!BackHistory.current.browser) return;
  late final BackLayer layer;
  layer = BackLayers.open(
    route: true,
    onBack: () {
      layer.suspend();
      unawaited(
        navigator.maybePop().whenComplete(() {
          if (layer.isOpen) layer.resume();
        }),
      );
    },
  );
  unawaited(route.popped.whenComplete(layer.close));
}

/// The forward and back duration of the route of a dialog opened from [context]
/// («Рух»): in a phone window, where a dialog is a page sliding up
/// (`DsDialog.fillsScreen`), as long as [DialogMotionKind.sheet]; elsewhere as
/// [DialogMotionKind.pop]; zero when the system asks for no animations. The
/// content's container animates itself on that animation ([DialogTransition]).
DialogMotion _motionOf(BuildContext context) {
  final window = MediaQuery.maybeSizeOf(context);
  final kind = window != null && DsDialog.fillsScreen(window)
      ? DialogMotionKind.sheet
      : DialogMotionKind.pop;
  return (
    open: DsMotion.of(context, kind.open),
    close: DsMotion.of(context, kind.close),
  );
}

/// The route of every dialog of the seam: a Material [DialogRoute] (barrier,
/// Esc, safe area, immediate focus) without its 150 ms fade. It passes its
/// animation to the content ([DialogMotionScope]), and the container
/// (`AppDialog`, `AppCard`, `AppSheet`) animates itself: a window grows in and
/// fades out, a phone page and a bottom sheet slide up and back down. [motion]
/// is how long it runs forward and back ([_motionOf]).
class _AppDialogRoute<T> extends DialogRoute<T> {
  _AppDialogRoute({
    required super.context,
    required super.builder,
    required this.motion,
    super.barrierColor,
    super.barrierDismissible,
    super.barrierLabel,
    super.settings,
  }) : super(animationStyle: AnimationStyle(duration: motion.open));

  final DialogMotion motion;

  @override
  Duration get reverseTransitionDuration => motion.close;

  @override
  Curve get barrierCurve => DsMotion.standard;

  @override
  Widget buildTransitions(
    BuildContext context,
    Animation<double> animation,
    Animation<double> secondaryAnimation,
    Widget child,
  ) => DialogMotionScope(
    animation: animation,
    open: motion.open,
    close: motion.close,
    child: child,
  );
}

/// The space a button drawn over the dialogs takes at the top end of the
/// window: [width] from its left edge to the window's right edge, [bottom] from
/// the window's top edge to its bottom.
typedef TopEndStrip = ({double width, double bottom});

/// The route of a dialog whose content animates itself: it lasts [motion] and
/// has no separate transition (the route fades the barrier).
class _OwnMotionRoute<T> extends RawDialogRoute<T> {
  _OwnMotionRoute({
    required this.motion,
    required super.pageBuilder,
    super.barrierDismissible,
    super.barrierColor,
    super.barrierLabel,
    super.settings,
  }) : super(transitionDuration: motion.open);

  final DialogMotion motion;

  @override
  Duration get reverseTransitionDuration => motion.close;

  @override
  Widget buildTransitions(
    BuildContext context,
    Animation<double> animation,
    Animation<double> secondaryAnimation,
    Widget child,
  ) => child;
}

/// The first dialog of a stack dims the page (`null`: the theme's scrim); the
/// dialogs over it add nothing.
Color? _barrierOf(int layer) => layer > 1 ? DsDialog.nestedBarrier : null;

/// What a dialog was opened from: the title of the page and the titles of
/// the cards between the page and the dialog, the nearest last.
typedef _Chain = ({String? page, List<String> cards});

/// The chain for a dialog opened from [context]: that of the dialog or card
/// containing [context] or, on a page, the page's title. It is read once, when
/// the dialog opens: it is the container's data, not a dependency of the
/// content (a native window gets it the same way).
_Chain _chainFrom(BuildContext context) {
  final scope = context.getInheritedWidgetOfExactType<_ChainScope>();
  if (scope != null) return scope.chain;
  // A field is inside its page, but the page's own context (the one a module's
  // contribution gets, `DocumentFormContext.context`) is above its frame, so
  // the frame it builds is the page.
  final page =
      context.findAncestorWidgetOfExactType<PageFrame>() ??
      _frameBelow(context);
  if (page == null) return (page: null, cards: const []);
  // The title of the page without its « *» of unsaved changes; the number
  // of a document is its subtitle, not a part of the path.
  final title = page.title.endsWith(' *')
      ? page.title.substring(0, page.title.length - 2)
      : page.title;
  return (page: title, cards: const []);
}

/// The first [PageFrame] built below [context]: the page whose own
/// context opened a dialog.
PageFrame? _frameBelow(BuildContext context) {
  PageFrame? found;
  void visit(Element e) {
    if (found != null) return;
    if (e.widget case final PageFrame frame) {
      found = frame;
      return;
    }
    e.visitChildElements(visit);
  }

  // Not while the tree builds: its children are being replaced then.
  final building =
      SchedulerBinding.instance.schedulerPhase ==
      SchedulerPhase.persistentCallbacks;
  if (context is Element && !building) context.visitChildElements(visit);
  return found;
}

/// A card's position, for its container (`AppCard`): what it was opened from,
/// that is the [page] and the [parents] (the cards under it). The container
/// shows the path from [pathOf] as the card's title («Надходження товарів і
/// послуг › Контрагент: створення › Фізична особа: створення») and sits [level]
/// steps of the cascade from the first card; a native window uses the same
/// string as the window title.
///
/// [showAppCard] captures the chain from the context it was called with and
/// [DialogHost] passes it on, so it survives a picker between a field and the
/// card created from it.
class CardPlacement {
  const CardPlacement({this.page, this.parents = const []});

  /// The title of the page the chain starts from, or `null` if unknown.
  final String? page;

  /// The titles of the cards under this one, the outermost first.
  final List<String> parents;

  /// How many cards lie under this one.
  int get level => parents.length;

  /// The page and the cards under this one, the outermost first.
  List<String> get chain => [?page, ...parents];

  /// The path of a card titled [title].
  String pathOf(String title) => [...chain, title].join(separator);

  static const separator = ' › ';

  /// The placement of the card that [context] belongs to, or `null` if it is
  /// not inside a [showAppCard] container (a page, a test).
  static CardPlacement? maybeOf(BuildContext context) {
    final card = context.dependOnInheritedWidgetOfExactType<_CardScope>();
    if (card == null) return null;
    final chain =
        context.dependOnInheritedWidgetOfExactType<_ChainScope>()?.chain ??
        (page: null, cards: const <String>[]);
    return CardPlacement(page: chain.page, parents: chain.cards);
  }

  /// For the container: wraps [child] (the content of the card titled [title])
  /// in the chain extended by this card, so whatever is opened from it is one
  /// level deeper.
  Widget around({required String title, required Widget child}) => _ChainScope(
    chain: (page: page, cards: [...parents, title]),
    child: child,
  );
}

class _ChainScope extends InheritedWidget {
  const _ChainScope({required this.chain, required super.child});

  final _Chain chain;

  @override
  bool updateShouldNotify(_ChainScope old) =>
      old.chain.page != chain.page ||
      old.chain.cards.join('\n') != chain.cards.join('\n');
}

/// The dialog is a card of [showAppCard].
class _CardScope extends InheritedWidget {
  const _CardScope({required super.child});

  @override
  bool updateShouldNotify(_CardScope old) => false;
}

/// A dialog's position in the stack of open dialogs (1 is the first).
class _LayerScope extends InheritedWidget {
  const _LayerScope({required this.layer, required super.child});

  final int layer;

  @override
  bool updateShouldNotify(_LayerScope old) => old.layer != layer;
}

/// The earliest day a date field's calendar offers: dates of birth,
/// hiring and old documents lie long before 2000.
final kFirstPickableDate = DateTime(1900);

/// The latest day a date field's calendar offers.
final kLastPickableDate = DateTime(2100, 12, 31);

/// The Material date picker opened through the seam. It takes the same
/// parameters as `showDatePicker`, and [builder] wraps the picker in the same
/// way. Its keyboard and double-click handling is in [DatePickerKeys]
/// (`core/ui/date_picker/`); only the call, that is the presentation of
/// dialogs, stays here. Page-bound like [showAppDialog]. The range defaults to
/// [kFirstPickableDate] .. [kLastPickableDate]; an [initialDate] outside it
/// (typed by hand) opens at the nearest bound instead of failing.
Future<DateTime?> showAppDatePicker({
  required BuildContext context,
  DateTime? initialDate,
  DateTime? firstDate,
  DateTime? lastDate,
  DateTime? currentDate,
  DatePickerEntryMode initialEntryMode = DatePickerEntryMode.calendar,
  String? helpText,
  String? cancelText,
  String? confirmText,
  Locale? locale,
  bool useRootNavigator = true,
  TransitionBuilder? builder,
  bool pageBound = true,
}) {
  final first = firstDate ?? kFirstPickableDate;
  final last = lastDate ?? kLastPickableDate;
  final initial = initialDate == null
      ? null
      : initialDate.isBefore(first)
      ? first
      : initialDate.isAfter(last)
      ? last
      : initialDate;
  Widget picker = DatePickerDialog(
    initialDate: initial,
    firstDate: first,
    lastDate: last,
    currentDate: currentDate,
    initialEntryMode: initialEntryMode,
    helpText: helpText,
    cancelText: cancelText,
    confirmText: confirmText,
  );
  if (locale != null) {
    picker = Localizations.override(
      context: context,
      locale: locale,
      child: picker,
    );
  }
  // The calendar is a window on every screen: it grows in and fades out on the
  // seam's route like every dialog.
  return _show<DateTime>(
    context,
    pageBound: pageBound,
    barrierDismissible: true,
    useRootNavigator: useRootNavigator,
    builder: (context) => DialogTransition(
      kind: DialogMotionKind.pop,
      child: DatePickerKeys(child: builder?.call(context, picker) ?? picker),
    ),
  );
}

/// The root of the content of every dialog opened through [showAppDialog].
///
/// [DialogPresentation.overlay] (today): the content is a route of the app's
/// navigator, under the app's `Localizations`, `Overlay`, `Navigator` and
/// router. The host re-applies the [themes] captured at the call
/// (`InheritedTheme.capture`: the theme of the section or form the dialog was
/// opened from) and, when [pageBound], closes the dialog with its page.
///
/// [DialogPresentation.window] (once Flutter windowing is stable): the content
/// is built under `WindowManager` through a `ViewAnchor`, outside
/// `MaterialApp`, so it inherits nothing from it. The host is the single place
/// that gives it back, from the context captured at the call:
/// * the captured themes (as now);
/// * `Localizations.override` from the navigator's context (Ukrainian Material
///   texts, date formats);
/// * the router (`InheritedGoRouter`), so that [ClosesWithPage] and links work;
/// * a nested `Navigator` (which also brings an `Overlay` for menus, tooltips
///   and text selection) whose only route forwards its pop to the window route
///   of the app's navigator, so `Navigator.of(context).pop(x)` inside the
///   content still closes the dialog with `x`, and dialogs opened from the
///   content stack as their own windows.
///
/// Riverpod state needs nothing: `ProviderScope` is above `WindowManager`.
class DialogHost extends StatelessWidget {
  const DialogHost({
    super.key,
    required this.themes,
    required this.child,
    this.pageBound = true,
    this.layer,
    this.chain,
    this.card = false,
  });

  /// Themes of the context the dialog was opened from.
  final CapturedThemes themes;
  final bool pageBound;
  final Widget child;

  /// The dialog's position in the stack of open dialogs; 1 is the first.
  final int? layer;

  /// What the dialog was opened from — the page and the cards under it
  /// ([CardPlacement]).
  final ({String? page, List<String> cards})? chain;

  /// The dialog is a card of [showAppCard].
  final bool card;

  /// The layer of the dialog [context] is in ([layer]); a dialog with
  /// [openCount] above it has another dialog over it.
  static int? layerOf(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<_LayerScope>()?.layer;

  /// The number of open dialogs (each one has a [DialogHost]). The app root
  /// uses it to show the «Повідомити про проблему» button over a dialog's
  /// barrier. The value changes after the frame that opened or closed a dialog,
  /// so its listeners may rebuild.
  static final ValueListenable<int> openCount = _openCount;
  static final _openCount = ValueNotifier<int>(0);

  /// The layer of the topmost open card ([showAppCard]), or 0 if there is none;
  /// a card under it shows only its header (`DsDialog.coveredByCard`). Like
  /// [openCount], it changes after the frame.
  static final ValueListenable<int> topCard = _topCard;
  static final _topCard = ValueNotifier<int>(0);
  static final _cardLayers = <int>[];

  /// The layer of the topmost open dialog that fills the window (a phone page
  /// or a full-size window, [FillsWindow]), or 0 if there is none. When it is
  /// the top layer ([openCount]), the top bar is hidden under an opaque page
  /// rather than dimmed, and the buttons over the dialogs sit on its header, in
  /// their strip ([topEndRoom]). Like [openCount], it changes after the frame.
  static final ValueListenable<int> topFill = _topFill;
  static final _topFill = ValueNotifier<int>(0);
  static final _fillLayers = <int>[];

  /// The width of the strip at the top end of the window taken by the buttons
  /// drawn over the dialogs, from the left edge of the leftmost one to the
  /// window's right edge: the shell's «Повідомити про проблему» and the
  /// modules' dock buttons, which stay at hand over a dialog. A dialog that
  /// fills the window as a page keeps its header clear of the strip, so the
  /// buttons cover no title and no button. 0 if there are none.
  static final ValueListenable<double> topEndRoom = _topEndRoom;
  static final _topEndRoom = ValueNotifier<double>(0);

  /// How far those buttons reach down from the window's top edge: the bottom of
  /// the lowest one. A banner over the top bar («Оновити програму») pushes them
  /// below the header of a dialog page; such a dialog then starts under them
  /// ([DsDialog.belowTopEnd]). 0 if there are none.
  static final ValueListenable<double> topEndBottom = _topEndBottom;
  static final _topEndBottom = ValueNotifier<double>(0);
  static final _topEndStrips = <Object, TopEndStrip>{};

  /// Adds a listener called just before a dialog opens, with the context that
  /// opens it. Whatever floats over the dialogs measures where it is now (a
  /// banner may have moved it since its last layout), so the dialog lays out
  /// with the strip as it is, and the shell learns whether its panel opened the
  /// dialog.
  static void addOpeningListener(void Function(BuildContext opener) listener) =>
      _opening.add(listener);
  static void removeOpeningListener(
    void Function(BuildContext opener) listener,
  ) => _opening.remove(listener);
  static final _opening = <void Function(BuildContext opener)>{};

  /// Records that [owner] floats over the dialogs in [strip]; `null` means it
  /// no longer does. The reserved room is the largest width and the lowest
  /// bottom among the strips.
  static void reserveTopEnd(Object owner, TopEndStrip? strip) {
    if (strip == null || strip.width <= 0) {
      _topEndStrips.remove(owner);
    } else {
      _topEndStrips[owner] = strip;
    }
    _topEndRoom.value = _topEndStrips.values
        .map((s) => s.width)
        .fold(0.0, math.max);
    _topEndBottom.value = _topEndStrips.values
        .map((s) => s.bottom)
        .fold(0.0, math.max);
  }

  @override
  Widget build(BuildContext context) {
    Widget content = KeepsFocus(child: themes.wrap(child));
    if (layer case final layer?) {
      content = _LayerScope(layer: layer, child: content);
    }
    if (card) content = _CardScope(child: content);
    if (chain case final chain?) {
      content = _ChainScope(chain: chain, child: content);
    }
    return _CountsOpen(
      cardLayer: card ? layer : null,
      child: pageBound ? ClosesWithPage(child: content) : content,
    );
  }
}

/// Counts its [DialogHost] in [DialogHost.openCount] while mounted.
class _CountsOpen extends StatefulWidget {
  const _CountsOpen({required this.child, this.cardLayer});

  final Widget child;

  /// A card's layer ([DialogHost.topCard]); `null` if this is not a card.
  final int? cardLayer;

  @override
  State<_CountsOpen> createState() => _CountsOpenState();
}

class _CountsOpenState extends State<_CountsOpen> {
  late final int? _card = widget.cardLayer;

  @override
  void initState() {
    super.initState();
    _change(1, _card);
  }

  @override
  void dispose() {
    _change(-1, _card);
    super.dispose();
  }

  /// After the frame: the listeners (above the navigator) must not be
  /// marked dirty while the tree is being built or finalized.
  static void _change(int delta, int? card) {
    WidgetsBinding.instance
      ..addPostFrameCallback((_) {
        DialogHost._openCount.value += delta;
        if (card == null) return;
        final layers = DialogHost._cardLayers;
        if (delta > 0) {
          layers.add(card);
        } else {
          layers.remove(card);
        }
        DialogHost._topCard.value = layers.fold(0, (a, b) => a > b ? a : b);
      })
      ..scheduleFrame();
  }

  @override
  Widget build(BuildContext context) => widget.child;
}

/// A dialog's container (`AppDialog`, `AppCard`) puts this around itself: while
/// [fills] is true (a phone page, a full-size window), its layer counts in
/// [DialogHost.topFill]. It is always in the tree, so a dialog that turns from
/// a window into a page keeps its state.
class FillsWindow extends StatefulWidget {
  const FillsWindow({super.key, required this.fills, required this.child});

  final bool fills;
  final Widget child;

  @override
  State<FillsWindow> createState() => _FillsWindowState();
}

class _FillsWindowState extends State<FillsWindow> {
  int? _counted;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _sync();
  }

  @override
  void didUpdateWidget(FillsWindow old) {
    super.didUpdateWidget(old);
    _sync();
  }

  @override
  void dispose() {
    _set(null);
    super.dispose();
  }

  void _sync() => _set(widget.fills ? DialogHost.layerOf(context) : null);

  /// After the frame, as [DialogHost.openCount]: the listeners are above
  /// the navigator.
  void _set(int? layer) {
    if (layer == _counted) return;
    final was = _counted;
    _counted = layer;
    WidgetsBinding.instance
      ..addPostFrameCallback((_) {
        final layers = DialogHost._fillLayers;
        if (was != null) layers.remove(was);
        if (layer != null) layers.add(layer);
        DialogHost._topFill.value = layers.fold(0, math.max);
      })
      ..scheduleFrame();
  }

  @override
  Widget build(BuildContext context) => widget.child;
}

/// Keeps the keyboard in the dialog ([DialogHost] adds it to every dialog):
/// while the dialog is the top route, focus cannot move to the page under it.
///
/// A modal route does not stop the page's code from requesting focus (a row tap
/// decided after the double-click delay, a list that refocuses itself after
/// loading). Focus would then sit on the page under the dialog, and the page's
/// keys (Ins, F2, Del, Enter of `CallbackShortcuts`) would act behind the
/// dialog while Esc no longer closed it. When the primary focus leaves the
/// dialog's focus scope while the dialog is the current route, it is given back
/// (to the field or button that had it). Routes above the dialog (a menu, a
/// picker, the next dialog) are unaffected, since the dialog is not current
/// then.
class KeepsFocus extends StatefulWidget {
  const KeepsFocus({super.key, required this.child});

  final Widget child;

  @override
  State<KeepsFocus> createState() => _KeepsFocusState();
}

class _KeepsFocusState extends State<KeepsFocus> {
  ModalRoute<Object?>? _route;

  /// The route's focus scope: the dialog's fields and buttons.
  FocusScopeNode? _scope;
  bool _scheduled = false;

  @override
  void initState() {
    super.initState();
    FocusManager.instance.addListener(_onFocus);
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _route = ModalRoute.of(context);
    _scope = FocusScope.of(context);
  }

  @override
  void dispose() {
    FocusManager.instance.removeListener(_onFocus);
    super.dispose();
  }

  /// Whether the focus is somewhere it must not be: outside this dialog
  /// while the dialog is on top.
  bool get _escaped {
    final route = _route;
    if (!mounted || route == null || !route.isCurrent || !route.isActive) {
      return false;
    }
    final focus = FocusManager.instance.primaryFocus;
    if (focus == null) return false;
    final scope = _scope;
    if (scope == null) return false;
    return focus != scope && !focus.ancestors.contains(scope);
  }

  void _onFocus() {
    if (_scheduled || !_escaped) return;
    // Not inside the focus manager's notification.
    _scheduled = true;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      _scheduled = false;
      if (_escaped) _scope?.requestFocus();
    });
    WidgetsBinding.instance.scheduleFrame();
  }

  @override
  Widget build(BuildContext context) => widget.child;
}

/// Goes into a dialog's route ([DialogHost] does it for a page-bound one). When
/// the page under the dialog changes (browser «Назад», a link, Alt+1…9), the
/// dialog closes with `null` instead of staying over the new page and writing
/// its choice into a closed form. Each of the stacked dialogs (a picker, a card
/// created from it, a picker of that card) closes, so the whole stack goes.
class ClosesWithPage extends StatefulWidget {
  const ClosesWithPage({super.key, required this.child});

  final Widget child;

  @override
  State<ClosesWithPage> createState() => _ClosesWithPageState();
}

class _ClosesWithPageState extends State<ClosesWithPage> {
  GoRouter? _router;
  Object? _page;
  bool _closed = false;

  /// Identifies the shown page by its address and the key of the topmost match
  /// (a pushed page with the same address is another page).
  static Object? _pageOf(GoRouter router) {
    final config = router.routerDelegate.currentConfiguration;
    return (config.uri, config.isEmpty ? null : config.last.pageKey);
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (_router != null) return;
    final router = GoRouter.maybeOf(context);
    if (router == null) return;
    _router = router;
    _page = _pageOf(router);
    router.routerDelegate.addListener(_onRoute);
  }

  @override
  void dispose() {
    _router?.routerDelegate.removeListener(_onRoute);
    super.dispose();
  }

  void _onRoute() {
    final router = _router;
    if (_closed || !mounted || router == null || _pageOf(router) == _page) {
      return;
    }
    final route = ModalRoute.of(context);
    if (route == null || !route.isActive) return;
    _closed = true;
    // Not `pop`: a menu of the dialog, or another dialog, may be above it.
    route.navigator?.removeRoute(route);
  }

  @override
  Widget build(BuildContext context) => widget.child;
}
