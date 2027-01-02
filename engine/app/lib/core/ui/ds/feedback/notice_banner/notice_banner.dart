import 'dart:math' as math;

import 'package:flutter/rendering.dart';
import 'package:material_ui/material_ui.dart';

import '../../../../diagnostics/client_diagnostics.dart';
import '../../icons/ds_icons.dart';
import '../../page/page_style.dart';
import '../../semantics_id.dart';
import '../../tokens/ds_ground.dart';
import '../../tokens/ds_text.dart';
import '../../tokens/ds_shape.dart';
import '../../tokens/ds_tokens.dart';
import '../../tokens/ds_tone.dart';

/// Banner and status mark sizes that the shared tokens do not cover.
abstract final class DsNotice {
  /// Height of the content line of a banner: its buttons
  /// ([DsSize.button]), so a banner with and without actions is equally
  /// high.
  static const double lineHeight = DsSize.button;

  /// The padding of a banner, the same for every banner in the client.
  static const padding = EdgeInsets.symmetric(
    horizontal: DsSpace.lg,
    vertical: DsSpace.xs,
  );

  /// Padding of a dense banner (a panel only ~60 px high, a dialog note).
  static const densePadding = EdgeInsets.symmetric(
    horizontal: DsSpace.lg,
    vertical: DsSpace.xxs,
  );

  /// Gap between the icon, the text and the actions.
  static const double gap = DsSpace.md;

  /// The inset of a bar ([NoticeBanner.bar]) from each of its edges and between
  /// its actions.
  static const double barInset = DsSpace.md;

  /// Padding of a bar: [barInset] on every side.
  static const barPadding = EdgeInsets.all(barInset);

  /// The minimum width of the text beside the actions: actions that would leave
  /// it less go under the text, at the end (on a phone or a narrow panel), so
  /// the text does not break into one letter per line.
  static const double minTextWidth = 160;

  /// Gap between the text and the actions under it.
  static const double lineGap = DsSpace.xs;
}

/// Default icon of a banner of [tone].
IconData noticeIconOf(StatusTone tone) => switch (tone) {
  StatusTone.success => DsIcons.check,
  StatusTone.warning => DsIcons.warning,
  StatusTone.error => DsIcons.error,
  StatusTone.info || StatusTone.neutral => DsIcons.info,
  StatusTone.pending => DsIcons.clock,
};

/// [details] without repeats: each line once, none that only repeats
/// [text] (compared without the case, the spaces around and a final dot).
List<String> distinctDetails(String text, Iterable<String> details) {
  String norm(String s) {
    final t = s.trim().toLowerCase();
    return t.endsWith('.') ? t.substring(0, t.length - 1).trimRight() : t;
  }

  final seen = {norm(text)};
  return [
    for (final d in details)
      if (d.trim().isNotEmpty && seen.add(norm(d))) d,
  ];
}

/// A notice above or inside a form, page, panel or dialog: the client's only
/// banner («Стани, банери, статуси»).
///
/// The [tone] gives its meaning ([StatusTone.warning] needs attention but does
/// not block, [StatusTone.error] blocks the work, [StatusTone.info] explains)
/// and sets the background, text and icon colours. [text] is the message, and
/// [details] are extra lines under it (the field messages of a validation
/// error). [actions] are ordinary buttons (`TextButton`, `FilledButton.tonal`)
/// to the right of the text, in the Tab order of the banner's position on the
/// screen; [onClose] adds «Закрити». If the actions would leave the text less
/// than [DsNotice.minTextWidth] (a phone, a narrow panel), they wrap under the
/// text, at the end.
///
/// [strong] is a part of [text] shown in bold (its first occurrence): the one
/// phrase of the message that must not be missed. [highlight] makes a banner
/// that invites rather than reports (an offer of the program): it uses the
/// theme's secondary container and the text colour on it instead of the colours
/// of [tone], though [tone] still gives the default icon.
///
/// [lead] is a graphic that opens the [text] line (the program logo in «Це демо
/// [логотип] · …»): it sits right before the text, centred on its line, in the
/// banner's text style.
///
/// [strip] is a banner across the whole width of a form or panel, flush with
/// its edges (no corner radius); otherwise it is a rounded box inside a page,
/// card or dialog. [dense] is the compact variant for panels and dialogs:
/// caption text, a smaller icon, less padding. [bar] is a strip over
/// the whole window: its icon, text and actions (a field and a button) are
/// [DsNotice.barInset] from every edge and from each other.
///
/// The [key] is on the banner itself; keys of [actions] stay on the buttons.
/// Semantics: the message of a banner with a text key is `status:<key>`; an
/// action built in place with a text key is `action:<key>`, as is «Закрити»
/// with a [closeKey].
class NoticeBanner extends StatelessWidget {
  const NoticeBanner({
    super.key,
    required this.tone,
    required this.text,
    this.icon,
    this.details = const [],
    this.actions = const [],
    this.onClose,
    this.closeKey,
    this.strip = false,
    this.dense = false,
    this.bar = false,
    this.strong,
    this.highlight = false,
    this.lead,
    this.diagnostics,
  }) : assert(!(bar && dense), 'a bar is as high as the top bar');

  final StatusTone tone;
  final String text;

  /// The icon; if `null`, the icon of the tone ([noticeIconOf]).
  final IconData? icon;

  /// Extra lines under [text], shown as a list.
  final List<String> details;
  final List<Widget> actions;

  /// «Закрити» of a dismissible banner.
  final VoidCallback? onClose;

  /// Key of the «Закрити» button.
  final Key? closeKey;
  final bool strip;
  final bool dense;

  /// A strip over the window, its parts [DsNotice.barInset] apart.
  final bool bar;

  /// A part of [text] shown bold.
  final String? strong;

  /// Uses the colours of an invitation instead of those of [tone].
  final bool highlight;

  /// A graphic before [text], in its line.
  final Widget? lead;

  /// What an error banner records for a bug report instead of its text:
  /// the error itself too, when the text shown hides it (`ErrorBanner`).
  final String? diagnostics;

  @override
  Widget build(BuildContext context) {
    if (tone == StatusTone.error) {
      // The errors the user saw go into a bug report.
      ClientDiagnostics.instance.recordError(
        'banner',
        diagnostics ?? [text, ...details].join('\n'),
      );
    }
    final scheme = Theme.of(context).colorScheme;
    final fg = highlight
        ? scheme.onSecondaryContainer
        : scheme.onToneContainer(tone);
    final bg = highlight
        ? scheme.secondaryContainer
        : scheme.toneContainer(tone);
    // A strip of several lines over a form gives its height to the rows under it
    // in a low window.
    final small =
        dense ||
        strip &&
            details.isNotEmpty &&
            DsBreakpoint.isLowWindow(MediaQuery.sizeOf(context));
    final textStyle = (small ? DsText.caption(context) : DsText.body(context))
        .copyWith(color: fg);
    final message = Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        _message(text, strong, textStyle, lead),
        for (final d in distinctDetails(text, details))
          Text('• $d', style: textStyle),
      ],
    );
    final trailing = [
      for (final a in actions) keyedAction(a),
      if (onClose != null)
        keyedAction(
          IconButton(
            key: closeKey,
            tooltip: 'Закрити',
            onPressed: onClose,
            icon: Icon(DsIcons.close, color: fg),
          ),
        ),
    ];
    // On the colour of a page a strip is a tile, as everything there.
    final floats =
        strip &&
        !DsShape.of(context).outlined &&
        Theme.of(context).extension<DsGround>() != null;
    final flush = (strip && !floats) || bar;
    final banner = Material(
      color: bg,
      shape: flush
          ? const RoundedRectangleBorder()
          : RoundedRectangleBorder(
              borderRadius: BorderRadius.circular(
                DsShape.of(context).radiusControl,
              ),
            ),
      clipBehavior: flush ? Clip.none : Clip.antiAlias,
      child: Padding(
        padding: bar
            ? DsNotice.barPadding
            : dense
            ? DsNotice.densePadding
            : DsNotice.padding,
        child: ConstrainedBox(
          constraints: BoxConstraints(
            minHeight: dense ? DsSize.iconButtonDense : DsNotice.lineHeight,
          ),
          child: Row(
            children: [
              Icon(
                icon ?? noticeIconOf(tone),
                size: dense ? DsSize.iconSm : DsSize.iconMd,
                color: fg,
              ),
              const SizedBox(width: DsNotice.gap),
              Expanded(
                child: trailing.isEmpty
                    ? withSemanticsId(keyedId('status', key), message)
                    : _TextAndActions(
                        children: [
                          withSemanticsId(keyedId('status', key), message),
                          Wrap(
                            spacing: bar ? DsNotice.barInset : DsSpace.xs,
                            runSpacing: bar ? DsNotice.barInset : 0,
                            alignment: WrapAlignment.end,
                            crossAxisAlignment: WrapCrossAlignment.center,
                            children: trailing,
                          ),
                        ],
                      ),
              ),
            ],
          ),
        ),
      ),
    );
    return floats
        ? Padding(
            padding: const EdgeInsets.fromLTRB(
              DsPage.gutter,
              0,
              DsPage.gutter,
              DsSpace.md,
            ),
            child: banner,
          )
        : banner;
  }
}

/// [text] with its first [strong] bold, after [lead]; the plain text
/// without either.
Widget _message(String text, String? strong, TextStyle style, Widget? lead) {
  final at = strong == null || strong.isEmpty ? -1 : text.indexOf(strong);
  if (at < 0 && lead == null) return Text(text, style: style);
  return Text.rich(
    TextSpan(
      children: [
        if (lead != null)
          WidgetSpan(
            alignment: PlaceholderAlignment.middle,
            child: DefaultTextStyle(style: style, child: lead),
          ),
        if (at < 0)
          TextSpan(text: text)
        else ...[
          TextSpan(text: text.substring(0, at)),
          TextSpan(
            text: strong,
            style: const TextStyle(fontWeight: DsFontWeight.strong),
          ),
          TextSpan(text: text.substring(at + strong!.length)),
        ],
      ],
    ),
    style: style,
  );
}

/// The text and actions of a banner. They share one line while the actions
/// leave the text [DsNotice.minTextWidth] (the text takes the rest, and the
/// actions sit at the end after [DsNotice.gap]). Otherwise the text takes the
/// whole width and the actions go on the line below, at the end, wrapped at the
/// full width.
class _TextAndActions extends MultiChildRenderObjectWidget {
  const _TextAndActions({required super.children})
    : assert(children.length == 2);

  @override
  RenderObject createRenderObject(BuildContext context) =>
      _RenderTextAndActions();
}

class _TextAndActionsData extends ContainerBoxParentData<RenderBox> {}

class _RenderTextAndActions extends RenderBox
    with
        ContainerRenderObjectMixin<RenderBox, _TextAndActionsData>,
        RenderBoxContainerDefaultsMixin<RenderBox, _TextAndActionsData> {
  RenderBox get _text => firstChild!;
  RenderBox get _actions => lastChild!;

  @override
  void setupParentData(RenderBox child) {
    if (child.parentData is! _TextAndActionsData) {
      child.parentData = _TextAndActionsData();
    }
  }

  /// Whether the actions, as wide as their one line, leave the text its
  /// least width at [width].
  bool _inLine(double width, double actionsWidth) =>
      width - actionsWidth - DsNotice.gap >= DsNotice.minTextWidth;

  @override
  double computeMinIntrinsicWidth(double height) => math.max(
    _text.getMinIntrinsicWidth(height),
    _actions.getMinIntrinsicWidth(height),
  );

  @override
  double computeMaxIntrinsicWidth(double height) =>
      _text.getMaxIntrinsicWidth(height) +
      DsNotice.gap +
      _actions.getMaxIntrinsicWidth(height);

  double _heightAt(double width) {
    final actionsWidth = _actions.getMaxIntrinsicWidth(double.infinity);
    if (_inLine(width, actionsWidth)) {
      return math.max(
        _text.getMaxIntrinsicHeight(width - actionsWidth - DsNotice.gap),
        _actions.getMaxIntrinsicHeight(actionsWidth),
      );
    }
    return _text.getMaxIntrinsicHeight(width) +
        DsNotice.lineGap +
        _actions.getMaxIntrinsicHeight(width);
  }

  @override
  double computeMinIntrinsicHeight(double width) => _heightAt(width);

  @override
  double computeMaxIntrinsicHeight(double width) => _heightAt(width);

  /// Lays out both children with [layoutChild] (real or dry layout); [place]
  /// receives their offsets. Returns the size.
  Size _layout(
    BoxConstraints constraints,
    ChildLayouter layoutChild, {
    void Function(Offset text, Offset actions)? place,
  }) {
    final width = constraints.maxWidth;
    // The height the banner has bounds both, as the row of a banner
    // bounded them (a panel lower than its banner).
    final maxHeight = constraints.maxHeight;
    // The actions on one line, at their natural width.
    var actions = layoutChild(_actions, BoxConstraints(maxHeight: maxHeight));
    if (_inLine(width, actions.width)) {
      final textWidth = width - actions.width - DsNotice.gap;
      final text = layoutChild(
        _text,
        BoxConstraints(
          minWidth: textWidth,
          maxWidth: textWidth,
          maxHeight: maxHeight,
        ),
      );
      final height = constraints.constrainHeight(
        math.max(text.height, actions.height),
      );
      place?.call(
        Offset(0, (height - text.height) / 2),
        Offset(width - actions.width, (height - actions.height) / 2),
      );
      return Size(width, height);
    }
    final text = layoutChild(_text, BoxConstraints.tightFor(width: width));
    actions = layoutChild(_actions, BoxConstraints(maxWidth: width));
    final top = text.height + DsNotice.lineGap;
    place?.call(Offset.zero, Offset(width - actions.width, top));
    return Size(width, constraints.constrainHeight(top + actions.height));
  }

  @override
  Size computeDryLayout(BoxConstraints constraints) =>
      _layout(constraints, ChildLayoutHelper.dryLayoutChild);

  @override
  void performLayout() {
    size = _layout(
      constraints,
      ChildLayoutHelper.layoutChild,
      place: (text, actions) {
        (_text.parentData! as _TextAndActionsData).offset = text;
        (_actions.parentData! as _TextAndActionsData).offset = actions;
      },
    );
  }

  @override
  void paint(PaintingContext context, Offset offset) =>
      defaultPaint(context, offset);

  @override
  bool hitTestChildren(BoxHitTestResult result, {required Offset position}) =>
      defaultHitTestChildren(result, position: position);
}
