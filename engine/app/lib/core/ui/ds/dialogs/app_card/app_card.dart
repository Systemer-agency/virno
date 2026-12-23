// The key goes to the Material [Dialog] this component builds, as in
// `AppDialog` (see `../app_dialog/app_dialog.dart`).
// ignore_for_file: use_key_in_widget_constructors, prefer_initializing_formals

import 'dart:math' as math;

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../../../actions/app_commands.dart';
import '../../../app_dialog/app_dialog.dart'
    show CardPlacement, DialogHost, FillsWindow;
import '../../../dialog_size.dart';
import '../app_dialog/app_dialog.dart' show DialogPrimary;
import '../../buttons/toolbar_icon_button/toolbar_icon_button.dart';
import '../../page/page_style.dart';
import '../../tokens/ds_text.dart';
import '../../tokens/ds_shape.dart';
import '../../tokens/ds_tokens.dart';
import '../dialog_style.dart';
import '../dialog_transition/dialog_transition.dart';

/// How much room a card asks of its container.
enum CardSize {
  /// A handful of fields (quick create): the width of a `medium` dialog,
  /// as high as the fields.
  compact,

  /// The whole form of a card: wide, as high as the fields; the body
  /// scrolls when they do not fit.
  full,

  /// Wide and as high as the container allows: the content has a part
  /// that fills it (a table).
  fill,
}

/// The container of a card opened with `showAppCard`, such as a new
/// counterparty from a document, or a new person from that counterparty. The
/// card's content is its [child] and the buttons; it declares what it is
/// ([title], [changed]), its type ([type]) and how much room it wants ([size]),
/// and knows nothing about where it is shown.
///
/// Its position is the [placement] that the seam gives (`DialogHost`): what the
/// card was opened from. The cards form a cascade: each is a dialog as high as
/// its content, anchored at its top-left corner, and each level is offset
/// [cascadeStep] down and right from the one under it, so the header of each
/// parent stays visible. The corner does not move when the card grows
/// ([CardSize.full]). A card with another card above it shows only its header
/// (`DsDialog.coveredByCard`); the page is dimmed once, under the whole stack.
///
/// The header is the path (`CardPlacement.pathOf`): the page and the cards
/// under this one are muted, and the card itself is strong. A path that does
/// not fit is cut at the beginning («… › Контрагент: створення › Фізична особа:
/// створення»); the tooltip shows the whole path. A native window takes the
/// same path as its title and the same step as its offset; then only the body
/// and the action row are drawn here.
///
/// The action row follows the standard order of dialogs («Порядок кнопок у
/// діалозі»): «Скасувати», the [actions], the [primary]; the [footer] is at the
/// left. The focus moves in the order a card is filled in: the fields of
/// [child], then [primary] (Enter in the last field lands on «Записати і
/// закрити»), the [actions], «Скасувати» and the [footer].
///
/// What is opened from [child] continues the chain with this card's [title]
/// (`CardPlacement.around`). Semantics: `dialog:card:<type>`.
///
/// **On a phone** (`DsDialog.fillsScreen`), every level of the cascade is a
/// page over the whole window, one over another without an offset: «Назад» (the
/// close button: [closeLabel] is its tooltip, and it has [cancelKey]) and the
/// path at the top, the fields filling the rest, and the [actions] and the
/// [primary] at the bottom with the [footer] above them. The path stays in the
/// header and is cut at the beginning if it does not fit, as in the cascade.
/// The state of [child] survives a switch between the two layouts (the phone is
/// rotated).
class AppCard extends StatefulWidget {
  const AppCard({
    Key? key,
    required this.title,
    required this.child,
    required this.onClose,
    this.type,
    this.changed = false,
    this.size = CardSize.compact,
    this.footer,
    this.actions = const [],
    this.primary,
    this.cancelKey,
    this.closeLabel = 'Скасувати',
    this.placement,
  }) : _key = key;

  final Key? _key;

  /// The card itself: «Контрагент: створення».
  final String title;

  /// The card's type code (`counterparty`), used in the semantics identifier
  /// `dialog:card:<type>`; `null` if there is none.
  final String? type;

  /// The card has unsaved changes: its title gets « *».
  final bool changed;
  final CardSize size;
  final Widget child;
  final Widget? footer;
  final List<Widget> actions;

  /// The main action: «Записати і закрити»; its Ctrl+Enter, unless it is
  /// dangerous, anywhere in the card ([DialogPrimary]).
  final DialogPrimary? primary;
  final Key? cancelKey;

  /// The label of the close button: «Скасувати» for a card that holds typed
  /// data, «Закрити» for one that only shows something (the explanation of a
  /// calculation).
  final String closeLabel;

  /// «Скасувати», the close icon and Esc of the content.
  final VoidCallback onClose;

  /// Where the card is shown; if `null`, the placement the seam gave
  /// (`CardPlacement.maybeOf`), and outside any seam a single cascade card.
  final CardPlacement? placement;

  /// The offset of a cascade level from the one under it: one header height
  /// down, so the parent's path stays readable.
  static const cascadeStep = Offset(DialogSize.inset, headerHeight);

  static const double headerHeight = 40;

  /// The width of a full card in the cascade: a card form is at most 900 wide
  /// plus its gutters, so a wider box would only add an empty band
  /// (`DialogSize.large` goes up to 1100).
  static const double wideWidth = 924;

  static const _alone = CardPlacement();

  /// The tooltip of the close icon.
  static String closeTooltip(BuildContext context) =>
      AppCommands.withKey(context, 'Закрити', DsDialog.closeKey);

  /// The box of a [size] card at [placement] in the window: the position of its
  /// top-left corner and its maximum width and height.
  static ({double left, double top, double width, double height}) boxOf(
    Size window,
    CardPlacement placement,
    CardSize size,
  ) {
    const inset = DialogSize.inset;
    final level = placement.level;
    final availW = math.max(0.0, window.width - 2 * inset);
    final wide = math.min(availW, wideWidth);
    // The first card is placed where a full card would be centred, so «Усі
    // реквізити» widens it to the right without moving its corner.
    final baseLeft = math.max(inset, (window.width - wide) / 2);
    final baseTop = (window.height * 0.1).clamp(inset, 5 * inset);
    // Deep levels stop at the edges rather than leave the window.
    final left = math.min(
      baseLeft + level * cascadeStep.dx,
      math.max(inset, window.width - inset - DialogSize.minWidth),
    );
    final top = math.min(
      baseTop + level * cascadeStep.dy,
      math.max(inset, window.height - inset - DialogSize.minHeight),
    );
    final want = size == CardSize.compact
        ? math.min(availW, DialogSize.medium.maxWidth)
        : wide;
    return (
      left: left,
      top: top,
      width: math.min(want, math.max(0.0, window.width - left - inset)),
      height: math.max(0.0, window.height - top - inset),
    );
  }

  @override
  State<AppCard> createState() => _AppCardState();
}

class _AppCardState extends State<AppCard> {
  /// The fields keep their state when the card switches between a window
  /// of the cascade and a page (a phone turned).
  final _body = GlobalKey(debugLabel: 'AppCard body');

  AppCard get w => widget;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final placement =
        w.placement ?? CardPlacement.maybeOf(context) ?? AppCard._alone;
    final window = MediaQuery.sizeOf(context);
    final page = DsDialog.fillsScreen(window);
    final fills = w.size == CardSize.fill;
    final content = DsDialog.covered(
      context,
      child: page
          ? _page(context, placement)
          : _scaffold(context, placement, fills),
    );
    final Widget dialog;
    if (page) {
      // A banner above the top bar pushes the buttons shown over dialogs lower
      // than the header, so the page starts below them.
      dialog = DsDialog.belowTopEnd(
        Dialog.fullscreen(key: w._key, child: content),
      );
    } else {
      final box = AppCard.boxOf(window, placement, w.size);
      dialog = Dialog(
        key: w._key,
        alignment: Alignment.topLeft,
        insetPadding: EdgeInsets.only(left: box.left, top: box.top),
        elevation: DsShape.of(context).elevationCard,
        shape: RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(DsShape.of(context).radiusDialog),
          side: BorderSide(color: scheme.outlineVariant),
        ),
        clipBehavior: Clip.antiAlias,
        child: fills
            ? SizedBox(width: box.width, height: box.height, child: content)
            : ConstrainedBox(
                constraints: BoxConstraints(
                  minWidth: box.width,
                  maxWidth: box.width,
                  maxHeight: box.height,
                ),
                child: content,
              ),
      );
    }
    final moving = FillsWindow(
      fills: page,
      child: DialogTransition(
        kind: page ? DialogMotionKind.sheet : DialogMotionKind.pop,
        // A window of the cascade grows from the middle of its top edge.
        origin: page ? Alignment.center : _originOf(window, placement),
        child: dialog,
      ),
    );
    final submit = w.primary?.submitIn(context);
    final Widget keyed = submit == null
        ? moving
        : CallbackShortcuts(
            bindings: {
              const PrimaryActivator(LogicalKeyboardKey.enter): submit,
              const PrimaryActivator(LogicalKeyboardKey.numpadEnter): submit,
            },
            child: moving,
          );
    final type = w.type;
    if (type == null) return keyed;
    return Semantics(
      identifier: 'dialog:card:$type',
      container: true,
      explicitChildNodes: true,
      child: keyed,
    );
  }

  /// The middle of the top edge of the cascade window, within the area of the
  /// route ([window]).
  Alignment _originOf(Size window, CardPlacement placement) {
    if (window.width <= 0 || window.height <= 0) return Alignment.topCenter;
    final box = AppCard.boxOf(window, placement, w.size);
    return Alignment(
      (box.left + box.width / 2) / window.width * 2 - 1,
      box.top / window.height * 2 - 1,
    );
  }

  static Widget _ordered(double order, Widget w) =>
      FocusTraversalOrder(order: NumericFocusOrder(order), child: w);

  String get _shown => w.changed ? '${w.title} *' : w.title;

  /// The card's path in its header; the tooltip shows the whole path.
  Widget _path(CardPlacement placement) => Tooltip(
    message: placement.pathOf(_shown),
    child: _PathTitle(chain: placement.chain, title: _shown),
  );

  /// The fields: anything opened from them is one level deeper.
  Widget _fields(CardPlacement placement) => _ordered(
    1,
    FocusTraversalGroup(
      child: placement.around(
        title: w.title,
        child: KeyedSubtree(key: _body, child: w.child),
      ),
    ),
  );

  /// The buttons at the end of the action row, «Скасувати» first unless it is
  /// at the top ([cancel] `false`, a phone page).
  Widget _buttons({required bool cancel}) => Wrap(
    alignment: WrapAlignment.end,
    crossAxisAlignment: WrapCrossAlignment.center,
    spacing: DsDialog.actionGap,
    runSpacing: DsSpace.xs,
    children: [
      if (cancel)
        _ordered(
          4,
          TextButton(
            key: w.cancelKey,
            onPressed: w.onClose,
            child: Text(w.closeLabel),
          ),
        ),
      for (final a in w.actions) _ordered(3, a),
      if (w.primary case final p?) _ordered(2, p.build()),
    ],
  );

  Widget _scaffold(BuildContext context, CardPlacement placement, bool fills) {
    final scheme = Theme.of(context).colorScheme;
    final header = SizedBox(
      height: AppCard.headerHeight,
      child: Padding(
        padding: const EdgeInsetsDirectional.only(
          start: DsSpace.xl,
          end: DsSpace.sm,
        ),
        child: Row(
          children: [
            Expanded(child: _path(placement)),
            const SizedBox(width: DsSpace.md),
            ToolbarIconButton(
              key: const Key('card-close'),
              icon: Icons.close,
              tooltip: AppCard.closeTooltip(context),
              dense: true,
              inTabOrder: false,
              onPressed: w.onClose,
            ),
          ],
        ),
      ),
    );
    final body = _fields(placement);
    // Under another card only the header stays readable.
    final below = DsDialog.coveredByCard(
      context,
      child: Column(
        mainAxisSize: fills ? MainAxisSize.max : MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          if (fills) Expanded(child: body) else Flexible(child: body),
          Divider(height: 1, color: scheme.outlineVariant),
          Padding(
            padding: const EdgeInsets.symmetric(
              horizontal: DsSpace.xl,
              vertical: DsSpace.lg,
            ),
            child: Row(
              children: [
                if (w.footer case final f?) _ordered(5, f),
                const SizedBox(width: DsDialog.actionGap),
                Expanded(child: _buttons(cancel: true)),
              ],
            ),
          ),
        ],
      ),
    );
    return FocusTraversalGroup(
      policy: OrderedTraversalPolicy(),
      child: Column(
        mainAxisSize: fills ? MainAxisSize.max : MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          header,
          Divider(height: 1, color: scheme.outlineVariant),
          if (fills) Expanded(child: below) else Flexible(child: below),
        ],
      ),
    );
  }

  /// The card as a page of a phone: «Назад» and the path on top, the
  /// fields over the rest of the window, the commands at the bottom.
  Widget _page(BuildContext context, CardPlacement placement) {
    final scheme = Theme.of(context).colorScheme;
    // The shell keeps its buttons over the dialogs at the top end of the
    // window, so the path stays out of their strip.
    final header = SizedBox(
      height: DsPage.titleBarHeight,
      child: ValueListenableBuilder<double>(
        valueListenable: DialogHost.topEndRoom,
        builder: (context, room, row) => Padding(
          padding: EdgeInsetsDirectional.only(
            start: DsSpace.xs,
            end: math.max(DsPage.gutter, room),
          ),
          child: row,
        ),
        child: Row(
          children: [
            _ordered(
              6,
              IconButton(
                key: w.cancelKey ?? DsDialog.backKey,
                tooltip: w.closeLabel,
                icon: const Icon(Icons.arrow_back),
                onPressed: w.onClose,
              ),
            ),
            const SizedBox(width: DsSpace.xs),
            Expanded(child: _path(placement)),
          ],
        ),
      ),
    );
    final hasRow = w.actions.isNotEmpty || w.primary != null;
    final footer = w.footer;
    return FocusTraversalGroup(
      policy: OrderedTraversalPolicy(),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          header,
          Divider(height: 1, color: scheme.outlineVariant),
          Expanded(child: _fields(placement)),
          if (hasRow || footer != null) ...[
            Divider(height: 1, color: scheme.outlineVariant),
            Padding(
              padding: const EdgeInsets.symmetric(
                horizontal: DsPage.gutter,
                vertical: DsSpace.md,
              ),
              child: Column(
                mainAxisSize: MainAxisSize.min,
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  if (footer != null) _ordered(5, footer),
                  if (footer != null && hasRow)
                    const SizedBox(height: DsSpace.sm),
                  if (hasRow) _buttons(cancel: false),
                ],
              ),
            ),
          ],
        ],
      ),
    );
  }
}

/// The path in one line: the chain steps back, the card itself is strong;
/// a path that does not fit loses its beginning.
class _PathTitle extends StatelessWidget {
  const _PathTitle({required this.chain, required this.title});

  final List<String> chain;
  final String title;

  @override
  Widget build(BuildContext context) {
    final strong = DsText.title(context).strong;
    final muted = DsText.title(context)
        .copyWith(color: Theme.of(context).colorScheme.onSurfaceVariant);
    TextSpan span(List<String> before) => TextSpan(
      children: [
        for (final t in before)
          TextSpan(text: '$t${CardPlacement.separator}', style: muted),
        TextSpan(text: title, style: strong),
      ],
    );
    return LayoutBuilder(
      builder: (context, constraints) {
        // The whole chain, then without its beginning, step by step.
        final variants = [
          chain,
          for (var skip = 1; skip <= chain.length; skip++)
            ['…', ...chain.skip(skip)],
        ];
        var chosen = span(const []);
        for (final v in variants) {
          final painter = TextPainter(
            text: span(v),
            maxLines: 1,
            textDirection: Directionality.of(context),
            textScaler: MediaQuery.textScalerOf(context),
          )..layout();
          final fits = painter.width <= constraints.maxWidth;
          painter.dispose();
          if (fits) {
            chosen = span(v);
            break;
          }
        }
        return Text.rich(chosen, maxLines: 1, overflow: TextOverflow.ellipsis);
      },
    );
  }
}
