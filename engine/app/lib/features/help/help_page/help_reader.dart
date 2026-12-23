import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/foundation.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/typed_ahead.dart';
import '../help_find.dart';
import '../help_models.dart';
import 'help_find_bar/help_find_bar.dart';
import '../../../core/ui/actions/app_commands.dart';

/// Ctrl+Shift+C copies the rule (the section) the reader is at, like «Копіювати
/// виклик» in «Опис API».
const helpCopySectionKey = PrimaryActivator(
  LogicalKeyboardKey.keyC,
  shift: true,
);

/// The first of [keys] (pieces in order) whose bottom is below the top of
/// [position]'s view; 0 if none is built.
int firstInViewOf(Map<int, GlobalKey> keys, ScrollPosition? position) {
  if (position == null) return 0;
  int? best;
  for (final MapEntry(key: i, value: key) in keys.entries) {
    final box = key.currentContext?.findRenderObject();
    if (box is! RenderBox || !box.hasSize || !box.attached) continue;
    final viewport = RenderAbstractViewport.maybeOf(box);
    if (viewport == null) continue;
    final top = viewport.getOffsetToReveal(box, 0).offset;
    if (top + box.size.height > position.pixels + 1 &&
        (best == null || i < best)) {
      best = i;
    }
  }
  return best ?? 0;
}

/// The last of [keys] whose top is above the bottom of [position]'s view; 0 if
/// none is built.
int lastInViewOf(Map<int, GlobalKey> keys, ScrollPosition? position) {
  if (position == null) return 0;
  int? best;
  for (final MapEntry(key: i, value: key) in keys.entries) {
    final box = key.currentContext?.findRenderObject();
    if (box is! RenderBox || !box.hasSize || !box.attached) continue;
    final viewport = RenderAbstractViewport.maybeOf(box);
    if (viewport == null) continue;
    final top = viewport.getOffsetToReveal(box, 0).offset;
    if (top < position.pixels + position.viewportDimension - 1 &&
        (best == null || i > best)) {
      best = i;
    }
  }
  return best ?? 0;
}

/// Whether a piece of Markdown has a link (a `[…](…)` or an address).
bool markdownHasLink(String markdown) =>
    markdown.contains('](') ||
    markdown.contains('http://') ||
    markdown.contains('https://') ||
    markdown.contains('www.');

/// The pieces of a page that the reader walks: the blocks of a «Можливості
/// програми» page (all built), or the items of the lazy list of a book page
/// (built only near the view).
abstract interface class ReaderPieces {
  int get length;

  /// Whether piece [i] may have a link or a button, checked without building
  /// it.
  bool mayHaveTargets(int i);

  /// The built piece [i]; `null` if it is not built.
  BuildContext? contextOf(int i);

  /// Brings piece [i] into view (building it); `null` if that was not possible.
  Future<BuildContext?> bring(int i);

  /// The first piece in the view.
  int firstInView();

  /// The last piece in the view.
  int lastInView();

  /// The heading that piece [i] starts with; `null` if it starts with text.
  HelpHeading? headingOf(int i);

  /// The text of piece [i] as it reads (its heading, then its text without
  /// Markdown marks). The page search counts its matches here, so the piece
  /// need not be built.
  String textOf(int i);
}

/// The help page's handle on the reader of its open page ([HelpReader.handle]):
/// the section the reader is in (for the contents) and the reader's search on
/// the page (Ctrl+F).
///
/// One handle lives as long as the help page; the reader of each page it shows
/// attaches to it.
class HelpReaderHandle {
  HelpReaderHandle();

  HelpReaderState? _reader;

  /// The anchor of the `##` / `###` heading of the section the reader is in:
  /// the last one that reached the top of the view, or the one chosen in the
  /// contents ([show]); `null` before the first one.
  ValueListenable<String?> get section => _section;
  final _section = ValueNotifier<String?>(null);

  /// The heading chosen in the contents or by a link, kept until the reader is
  /// scrolled by hand ([HelpReaderState]).
  String? _chosen;

  /// What was searched on the page last: the search of the next page opens
  /// with it.
  String _lastQuery = '';

  /// Whether a page with a reader is shown.
  bool get attached => _reader != null;

  /// Whether the search on the page is open.
  bool get findOpen => _reader?._findOpen ?? false;

  /// Opens the search on the page (again: the text in it is selected).
  void openFind() => _reader?.openFind();

  /// Heading [anchor] was chosen (a click in the contents, a link on the page):
  /// its section becomes current immediately, even when the end of the page
  /// does not let it reach the top, and stays current until the page is
  /// scrolled by hand.
  void show(String anchor) {
    _chosen = anchor;
    _reader?._sectionSoon();
  }

  /// The program moved the page to another place (its top): the section is
  /// again the one at the top of the view.
  void forget() {
    _chosen = null;
    _reader?._sectionSoon();
  }

  void dispose() => _section.dispose();
}

/// A button among the text the keyboard of the reader stops at, like a
/// link («Копіювати правило» at a heading of the book).
class ReaderAction extends StatelessWidget {
  const ReaderAction({
    super.key,
    required this.onActivate,
    required this.child,
  });

  final VoidCallback onActivate;
  final Widget child;

  @override
  Widget build(BuildContext context) => child;
}

/// A place in the text that the keyboard is on.
sealed class _Target {
  const _Target();

  /// Its rectangle in its own box.
  Rect get rect;

  /// The rectangles the frame goes around: a link that wraps onto the next line
  /// has one per line, so the text before it is not framed.
  List<Rect> get frames => [rect];
  RenderBox get box;
  void activate();
}

final class _LinkTarget extends _Target {
  _LinkTarget(this.paragraph, this.start, this.end, this.onTap);

  final RenderParagraph paragraph;
  final int start;
  final int end;
  final VoidCallback onTap;

  @override
  RenderBox get box => paragraph;

  @override
  Rect get rect {
    final lines = frames;
    if (lines.isEmpty) return Rect.zero;
    return lines.reduce((a, b) => a.expandToInclude(b));
  }

  /// The boxes of the link's text, merged into one rectangle per line.
  @override
  List<Rect> get frames {
    final boxes = paragraph.getBoxesForSelection(
      TextSelection(baseOffset: start, extentOffset: end),
    );
    final lines = <Rect>[];
    for (final b in boxes.map((b) => b.toRect())) {
      final same = lines.indexWhere(
        (l) => (l.top - b.top).abs() < 1 && (l.bottom - b.bottom).abs() < 1,
      );
      if (same < 0) {
        lines.add(b);
      } else {
        lines[same] = lines[same].expandToInclude(b);
      }
    }
    return lines;
  }

  @override
  void activate() => onTap();
}

final class _ActionTarget extends _Target {
  _ActionTarget(this.box, this.onActivate);

  @override
  final RenderBox box;
  final VoidCallback onActivate;

  @override
  Rect get rect => Offset.zero & box.size;

  @override
  void activate() => onActivate();
}

/// The links of the RichTexts and the [ReaderAction]s under [context], in
/// the order of reading (the order of the tree).
List<_Target> _targetsIn(BuildContext context) {
  final out = <_Target>[];
  void visit(Element e) {
    final w = e.widget;
    if (w is ReaderAction) {
      final box = e.findRenderObject();
      if (box is RenderBox && box.hasSize) {
        out.add(_ActionTarget(box, w.onActivate));
      }
      return;
    }
    if (w is RichText) {
      final p = e.renderObject;
      if (p is RenderParagraph) {
        var at = 0;
        _LinkTarget? last;
        w.text.visitChildren((span) {
          final length = switch (span) {
            final TextSpan t => t.text?.length ?? 0,
            _ => 1,
          };
          final tap =
              span is TextSpan && span.recognizer is TapGestureRecognizer
              ? (span.recognizer! as TapGestureRecognizer).onTap
              : null;
          if (tap != null && length > 0) {
            // A link split by emphasis is one link.
            if (last != null && last!.end == at && last!.onTap == tap) {
              last = _LinkTarget(p, last!.start, at + length, tap);
              out[out.length - 1] = last!;
            } else {
              last = _LinkTarget(p, at, at + length, tap);
              out.add(last!);
            }
          } else {
            last = null;
          }
          at += length;
          return true;
        });
      }
      return;
    }
    e.visitChildren(visit);
  }

  context.visitChildElements(visit);
  return out;
}

/// The text of a page with a reader's keys:
///
/// * ↑ ↓ move by a line, PgUp PgDn (Space, Shift+Space) by a screen, Home End
///   (Ctrl+Home, Ctrl+End) to the start and the end;
/// * Tab / Shift+Tab go to the next / previous link or button of the text in
///   reading order, from the first one in view, with a frame around it; Enter
///   opens it. Past the last (before the first), the keyboard moves on to the
///   rest of the window;
/// * ← → scroll a wide table in view sideways;
/// * Ctrl+A, then Ctrl+C copy the whole page as plain text ([copyAll]: every
///   part, not only what is built; paragraphs apart, a table row per line, its
///   cells separated by a tab); Ctrl+Shift+C copies the rule (section) the
///   reader is at ([copySection]). A selection made with the mouse is copied by
///   Ctrl+C as is ([SelectionArea]);
/// * Ctrl+F (the help page requests it through [handle]) searches the page
///   ([HelpFindBar]): every match is highlighted, the current one stronger and
///   in view, «3 з 12»; F3 / Shift+F3 go to the next / previous match here too,
///   and Esc closes the search.
///
/// The reader also tells [handle] the section it is in: the last `##` / `###`
/// heading that reached the top of the view.
class HelpReader extends StatefulWidget {
  const HelpReader({
    super.key,
    required this.controller,
    required this.focusNode,
    required this.pieces,
    required this.copyAll,
    required this.child,
    this.copySection,
    this.handle,
  });

  /// The section and the search for the help page; `null` if there is none.
  final HelpReaderHandle? handle;

  final ScrollController controller;
  final FocusNode focusNode;
  final ReaderPieces pieces;

  /// The whole page as plain text and what to say about it.
  final ({String text, String what}) Function() copyAll;

  /// The section the reader is at: that of the piece holding the Tab frame (its
  /// index), otherwise that of the first piece in view (`null`); a `null`
  /// result means the page has none.
  final ({String text, String what})? Function(int? piece)? copySection;
  final Widget child;

  /// One step of ↑ ↓.
  static const double line = 48;

  /// One step of ← → in a table.
  static const double sideways = 120;

  @override
  State<HelpReader> createState() => HelpReaderState();
}

class HelpReaderState extends State<HelpReader> {
  final _paintKey = GlobalKey();
  final _ring = ValueNotifier<_Target?>(null);

  /// The piece, and the position in it, of the target the keyboard is on.
  int? _piece;
  int _ordinal = -1;

  /// Ctrl+A was pressed: Ctrl+C copies the whole page.
  bool _all = false;

  // ---- the search on the page: its state ---------------------------------

  bool _findOpen = false;
  late final _findText = TextEditingController(
    text: widget.handle?._lastQuery ?? '',
  );
  final _findFocus = FocusNode(debugLabel: 'help.find');

  /// The query as typed, made once ([FindPattern]).
  var _pattern = FindPattern('');

  /// The text of each piece folded for the search ([foldForFind]) and the
  /// text it was folded from: a letter typed folds no piece again.
  final _folds = <int, (String, String)>{};

  /// The matches of each piece, counted in its text ([ReaderPieces.textOf]).
  var _counts = const <int>[];
  int _total = 0;

  /// The current match among all of them (from 0); -1 if there is none.
  int _match = -1;

  /// The matches drawn: of the built pieces near the view, by piece.
  final _hits = <int, List<_Hit>>{};

  /// The pieces whose matches [_hits] holds.
  (int, int)? _hitsRange;

  /// Repaints the match highlights.
  final _hitsChanged = ValueNotifier<int>(0);

  /// The targets of each piece, found once while the piece stays built the same
  /// way: Tab does not walk the piece's tree again, so the cost of a key press
  /// does not grow with the page.
  final _cache = <int, (BuildContext, List<_Target>)>{};

  @override
  void initState() {
    super.initState();
    _attach(widget.handle);
    widget.controller.addListener(_onScroll);
    _sectionSoon();
  }

  void _attach(HelpReaderHandle? handle) {
    if (handle == null) return;
    handle._reader = this;
    handle._chosen = null;
  }

  void _detach(HelpReaderHandle? handle) {
    if (handle != null && handle._reader == this) handle._reader = null;
  }

  @override
  void didUpdateWidget(HelpReader oldWidget) {
    super.didUpdateWidget(oldWidget);
    // The text may have changed (a part came, the list of the book came).
    _cache.clear();
    if (oldWidget.handle != widget.handle) {
      _detach(oldWidget.handle);
      _attach(widget.handle);
    }
    if (oldWidget.controller != widget.controller) {
      oldWidget.controller.removeListener(_onScroll);
      widget.controller.addListener(_onScroll);
    }
    // A part of a book page has arrived, so its matches count too.
    if (_findOpen && _findText.text.trim().isNotEmpty) {
      _count(keepCurrent: true);
      _hitsRange = null;
      _hitsSoon();
    }
    _sectionSoon();
  }

  @override
  void dispose() {
    widget.controller.removeListener(_onScroll);
    _detach(widget.handle);
    _ring.dispose();
    _findText.dispose();
    _findFocus.dispose();
    _hitsChanged.dispose();
    super.dispose();
  }

  void _onScroll() {
    _sectionSoon();
    if (_findOpen && _total > 0) _hitsSoon();
  }

  // ---- the section the reader is in ----------------------

  bool _sectionQueued = false;

  /// Works out the section after the frame: the pieces are laid out then.
  void _sectionSoon() {
    if (_sectionQueued || widget.handle == null) return;
    _sectionQueued = true;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      _sectionQueued = false;
      if (mounted) _updateSection();
    });
    // Requests a frame, because a choice in the contents comes without one.
    WidgetsBinding.instance.ensureVisualUpdate();
  }

  void _updateSection() {
    final handle = widget.handle;
    if (handle == null || handle._reader != this) return;
    final chosen = handle._chosen;
    final resolved = chosen == null ? null : _sectionOfAnchor(chosen);
    if (chosen != null && resolved == null) handle._chosen = null;
    handle._section.value = resolved ?? _sectionAtTop();
  }

  /// The anchor of the section heading (`##` / `###`) of piece [i].
  String? _sectionAnchorOf(int i) {
    final h = widget.pieces.headingOf(i);
    return h != null && h.level >= 2 && h.level <= 3 ? h.anchor : null;
  }

  /// The section that [anchor] is in: its own heading, or for a deeper heading
  /// the section above it; `null` if there is no such heading on the page.
  String? _sectionOfAnchor(String anchor) {
    final pieces = widget.pieces;
    for (var i = 0; i < pieces.length; i++) {
      if (pieces.headingOf(i)?.anchor != anchor) continue;
      for (var j = i; j >= 0; j--) {
        final s = _sectionAnchorOf(j);
        if (s != null) return s;
      }
      return null;
    }
    return null;
  }

  /// The last section heading that reached the top of the view (one a line
  /// below the top counts too, because the heading that a link or the contents
  /// put at the top is a few pixels under it); `null` if the view is above the
  /// first one.
  String? _sectionAtTop() {
    final p = _position;
    final pieces = widget.pieces;
    if (p == null || pieces.length == 0) return null;
    final first = pieces.firstInView();
    final top = p.pixels + HelpReader.line;
    String? found;
    for (var i = first; i < pieces.length; i++) {
      final box = pieces.contextOf(i)?.findRenderObject();
      if (box is! RenderBox || !box.attached || !box.hasSize) break;
      final viewport = RenderAbstractViewport.maybeOf(box);
      if (viewport == null) break;
      if (viewport.getOffsetToReveal(box, 0).offset > top) break;
      found = _sectionAnchorOf(i) ?? found;
    }
    if (found != null) return found;
    for (var i = math.min(first, pieces.length) - 1; i >= 0; i--) {
      final s = _sectionAnchorOf(i);
      if (s != null) return s;
    }
    return null;
  }

  /// The page was scrolled by hand (a key of the reader, the wheel, a finger,
  /// the scroll bar): the chosen section gives way to the one at the top.
  void _byHand() {
    final handle = widget.handle;
    if (handle == null || handle._chosen == null) return;
    handle._chosen = null;
    _sectionSoon();
  }

  // ---- the search on the page --------------------------------

  /// Opens the on-page search with the keyboard in its field and the field's
  /// text selected (pressing Ctrl+F again selects it again). The field appears
  /// with the next frame, so letters typed meanwhile wait for it.
  void openFind() {
    final wasOpen = _findOpen;
    void focus() {
      _findFocus.requestFocus();
      _findText.selection = TextSelection(
        baseOffset: 0,
        extentOffset: _findText.text.length,
      );
    }

    // The letters typed right after Ctrl+F go into the field, however fast:
    // its text is selected before they come.
    TypedIntoField.begin(_findFocus);
    if (wasOpen && _findFocus.context != null) {
      focus();
      return;
    }
    setState(() => _findOpen = true);
    if (!wasOpen && _findText.text.trim().isNotEmpty) {
      _count(keepCurrent: false);
      _hitsSoon();
    }
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) focus();
    });
  }

  /// Closes the search: the highlights disappear and the keyboard goes back
  /// into the text.
  void closeFind() {
    if (!_findOpen) return;
    setState(() {
      _findOpen = false;
      _counts = const [];
      _total = 0;
      _match = -1;
      _hits.clear();
      _hitsRange = null;
    });
    _hitsChanged.value++;
    widget.focusNode.requestFocus();
  }

  void _onFindChanged(String text) {
    widget.handle?._lastQuery = text;
    setState(() => _count(keepCurrent: false));
    _hitsRange = null;
    _hits.clear();
    _hitsChanged.value++;
    if (_match >= 0) unawaited(_reveal());
  }

  /// Counts the matches of each piece; the current one is the first in or after
  /// the view, or with [keepCurrent] the same one, if it still exists.
  void _count({required bool keepCurrent}) {
    final pattern = _pattern = FindPattern(_findText.text);
    final pieces = widget.pieces;
    _counts = [
      for (var i = 0; i < pieces.length; i++)
        pattern.countInFolded(_foldedOf(i)),
    ];
    _total = _counts.fold(0, (a, b) => a + b);
    if (_total == 0) {
      _match = -1;
      return;
    }
    if (keepCurrent && _match >= 0) {
      _match = _match.clamp(0, _total - 1);
      return;
    }
    final first = pieces.firstInView();
    var before = 0;
    for (var i = 0; i < first && i < _counts.length; i++) {
      before += _counts[i];
    }
    _match = before < _total ? before : 0;
  }

  /// The text of piece [i] folded for the search, cached while the text stays
  /// the same.
  String _foldedOf(int i) {
    final text = widget.pieces.textOf(i);
    final kept = _folds[i];
    if (kept != null && kept.$1 == text) return kept.$2;
    final folded = foldForFind(text);
    _folds[i] = (text, folded);
    return folded;
  }

  /// The piece and the place in it of the match [index].
  (int, int)? _placeOf(int index) {
    var left = index;
    for (var i = 0; i < _counts.length; i++) {
      if (left < _counts[i]) return (i, left);
      left -= _counts[i];
    }
    return null;
  }

  /// Enter / F3 go to the next match, Shift+Enter / Shift+F3 to the previous
  /// one, wrapping around the end of the page.
  void _findStep({required bool back}) {
    if (_total == 0) return;
    setState(() {
      _match = ((_match < 0 ? 0 : _match) + (back ? -1 : 1)) % _total;
      if (_match < 0) _match += _total;
    });
    _hitsChanged.value++;
    unawaited(_reveal());
  }

  /// Brings the current match into view: its piece is built, and the page moves
  /// only when the match is not fully in sight (the search bar covers the top
  /// of the view), so that the match is a third from the top; a wide table
  /// scrolls sideways to it.
  ///
  /// Both move smoothly ([DsDuration.scroll], [DsMotion.standard]; immediately
  /// when the system asks for no animations). A motion never holds back the
  /// next key: F3 pressed during it turns the page to the next match from where
  /// it is, and whether that match is in sight is judged by where the page is
  /// going, not where it is passing.
  Future<void> _reveal() async {
    final place = _placeOf(_match);
    if (place == null) return;
    final (piece, at) = place;
    final pieces = widget.pieces;
    final ctx = pieces.contextOf(piece) ?? await pieces.bring(piece);
    if (!mounted || ctx == null || !ctx.mounted) return;
    _hits[piece] = _hitsIn(ctx, _pattern, _pageViewport);
    _hitsChanged.value++;
    final hits = _hits[piece]!;
    if (hits.isEmpty) return;
    final hit = hits[at.clamp(0, hits.length - 1)];
    final p = hit.paragraph;
    if (!p.attached) return;
    final rect = hit.rect;
    final duration = DsMotion.of(context, DsDuration.scroll);
    final viewport = _pageViewportOver(p);
    final position = _position;
    if (viewport != null && position != null) {
      // The offsets at which the match touches the top (bottom) of the view.
      final top = viewport.getOffsetToReveal(p, 0, rect: rect).offset;
      final bottom = viewport.getOffsetToReveal(p, 1, rect: rect).offset;
      final going = position.isScrollingNotifier.value ? _scrollingTo : null;
      final from = going ?? position.pixels;
      final seen =
          from <= top - helpFindClearance && from >= bottom + DsSpace.md;
      if (!seen) {
        final to = viewport
            .getOffsetToReveal(p, 1 / 3, rect: rect)
            .offset
            .clamp(position.minScrollExtent, position.maxScrollExtent);
        _glide(position, to, duration);
      }
    }
    // Scrolls a wide table sideways: only its own view, not the page.
    final table = hit.table;
    final clip = hit.clip;
    if (table != null && clip is RenderAbstractViewport) {
      RenderViewportBase.showInViewport(
        descendant: p,
        rect: rect.inflate(DsSpace.xl),
        viewport: clip as RenderAbstractViewport,
        offset: table,
        duration: duration,
        curve: DsMotion.standard,
      );
    }
    _byHand();
    _hitsSoon();
  }

  /// Where the page is currently gliding to ([_glide]); `null` if it is still.
  double? _scrollingTo;
  int _glides = 0;

  /// Moves the page to [to] smoothly over [duration] ([Duration.zero]:
  /// immediately).
  void _glide(ScrollPosition position, double to, Duration duration) {
    if (duration == Duration.zero) {
      position.jumpTo(to);
      return;
    }
    final run = ++_glides;
    _scrollingTo = to;
    unawaited(
      position
          .animateTo(to, duration: duration, curve: DsMotion.standard)
          .whenComplete(() {
            if (run == _glides) _scrollingTo = null;
          }),
    );
  }

  bool _hitsQueued = false;

  /// Finds the matches drawn near the view after the frame.
  void _hitsSoon() {
    if (_hitsQueued) return;
    _hitsQueued = true;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      _hitsQueued = false;
      if (mounted) _collectHits();
    });
  }

  /// Collects the matches of the built pieces near the view; a range already
  /// collected is not walked again on every frame of a scroll.
  void _collectHits() {
    if (!_findOpen || _total == 0) return;
    final pieces = widget.pieces;
    final from = math.max(0, pieces.firstInView() - 1);
    final to = math.min(pieces.length - 1, pieces.lastInView() + 1);
    if (_hitsRange == (from, to)) return;
    _hitsRange = (from, to);
    final pattern = _pattern;
    final page = _pageViewport;
    final current = _placeOf(_match)?.$1;
    _hits.removeWhere((i, _) => (i < from || i > to) && i != current);
    for (var i = from; i <= to; i++) {
      if (i >= _counts.length || _counts[i] == 0) {
        _hits.remove(i);
        continue;
      }
      final ctx = pieces.contextOf(i);
      if (ctx != null && ctx.mounted) _hits[i] = _hitsIn(ctx, pattern, page);
    }
    _hitsChanged.value++;
  }

  /// The match the reader marks as current; `null` if none is drawn.
  _Hit? get _currentHit {
    final place = _placeOf(_match);
    if (place == null) return null;
    final hits = _hits[place.$1];
    if (hits == null || hits.isEmpty) return null;
    return hits[place.$2.clamp(0, hits.length - 1)];
  }

  /// The text of the current match and the number of matches on the page, for
  /// the harnesses; `null` if the search is closed.
  ({String? current, int at, int total})? get found => !_findOpen
      ? null
      : (
          current: switch (_currentHit) {
            null => null,
            final h => h.paragraph.text.toPlainText().substring(h.start, h.end),
          },
          at: _match + 1,
          total: _total,
        );

  /// The number of matches currently drawn highlighted.
  int get litMatches => _hits.values.fold(0, (a, h) => a + h.length);

  /// Whether the current match is fully in view, below the search bar.
  bool get currentInView {
    final h = _currentHit;
    final view = _view;
    if (h == null || view == null || !h.paragraph.attached) return false;
    final r = h.paragraph.localToGlobal(h.rect.topLeft) & h.rect.size;
    return r.top >= view.top && r.bottom <= view.bottom;
  }

  List<_Target> _targetsOf(int i, BuildContext ctx) {
    final kept = _cache[i];
    if (kept != null &&
        identical(kept.$1, ctx) &&
        kept.$2.every((t) => t.box.attached)) {
      return kept.$2;
    }
    final found = _targetsIn(ctx);
    _cache[i] = (ctx, found);
    return found;
  }

  /// The reader on the screen.
  Rect? get _view {
    final own = context.findRenderObject();
    if (own is! RenderBox || !own.hasSize || !own.attached) return null;
    return own.localToGlobal(Offset.zero) & own.size;
  }

  /// [t] on the screen.
  Rect? _onScreen(_Target t) {
    if (!t.box.attached) return null;
    final r = t.rect;
    return t.box.localToGlobal(r.topLeft) & r.size;
  }

  /// What the keyboard is on: the text of the link or the key of the button
  /// (`book-copy-<anchor>`); `null` if nothing.
  String? get standsOn {
    final t = _current;
    return switch (t) {
      null => null,
      final _LinkTarget l => l.paragraph.text.toPlainText().substring(
        l.start,
        l.end,
      ),
      final _ActionTarget a => _keyOfBox(a.box),
    };
  }

  /// The frame's rectangles (in the target's box), one per line.
  List<Rect> get frames => _current?.frames ?? const [];

  String? _keyOfBox(RenderBox box) {
    String? found;
    void visit(Element e) {
      if (found != null) return;
      if (e.widget is ReaderAction && e.findRenderObject() == box) {
        final k = e.widget.key;
        found = k is ValueKey<String> ? k.value : '$k';
        return;
      }
      e.visitChildren(visit);
    }

    context.visitChildElements(visit);
    return found;
  }

  /// Forgets the target (the page changed, a click).
  void reset() {
    _piece = null;
    _ordinal = -1;
    _ring.value = null;
  }

  ScrollPosition? get _position =>
      widget.controller.hasClients ? widget.controller.position : null;

  void _by(double delta) {
    final p = _position;
    if (p == null) return;
    p.jumpTo((p.pixels + delta).clamp(p.minScrollExtent, p.maxScrollExtent));
    _byHand();
    _forgetIfAway();
  }

  void _screen(int sign) {
    final p = _position;
    if (p == null) return;
    _by(
      sign * math.max(HelpReader.line, p.viewportDimension - HelpReader.line),
    );
  }

  void _edge(bool end) {
    final p = _position;
    if (p == null) return;
    p.jumpTo(end ? p.maxScrollExtent : p.minScrollExtent);
    // A lazy list knows its end only when the last items are built, so the
    // extent grows after the jump; the jump is repeated until the extent stops
    // changing.
    if (end) unawaited(_toEnd(p.maxScrollExtent, 8));
    _byHand();
    _forgetIfAway();
  }

  Future<void> _toEnd(double was, int left) async {
    await WidgetsBinding.instance.endOfFrame;
    final p = _position;
    if (p == null || left == 0) return;
    if (p.maxScrollExtent == was && p.pixels == was) return;
    p.jumpTo(p.maxScrollExtent);
    await _toEnd(p.maxScrollExtent, left - 1);
  }

  // ---- links and buttons -------------------------------------------------

  /// Whether a target lies after the current one (before it with [back]): if
  /// so, the key is the reader's, otherwise the keyboard moves on.
  ///
  /// Without a current place, Tab starts at the first target in view and
  /// Shift+Tab at the last one in view (or the last one above it: after End,
  /// where the end of a page has no link, the last link of the page).
  bool _hasMore({required bool back}) {
    final pieces = widget.pieces;
    if (_piece == null) {
      if (back) {
        for (var i = pieces.lastInView(); i >= 0; i--) {
          if (pieces.mayHaveTargets(i)) return true;
        }
      } else {
        for (var i = pieces.firstInView(); i < pieces.length; i++) {
          if (pieces.mayHaveTargets(i)) return true;
        }
      }
      return false;
    }
    final from = _piece!;
    final ctx = pieces.contextOf(from);
    if (ctx != null) {
      final n = _targetsOf(from, ctx).length;
      if (back ? _ordinal > 0 : _ordinal + 1 < n) return true;
    }
    if (back) {
      for (var i = from - 1; i >= 0; i--) {
        if (pieces.mayHaveTargets(i)) return true;
      }
    } else {
      for (var i = from + 1; i < pieces.length; i++) {
        if (pieces.mayHaveTargets(i)) return true;
      }
    }
    return false;
  }

  Future<void> _step({required bool back}) async {
    final pieces = widget.pieces;
    final fresh = _piece == null;
    var i = _piece ?? (back ? pieces.lastInView() : pieces.firstInView());
    var k = fresh ? (back ? 1 << 30 : -1) : _ordinal;
    final view = fresh ? _view : null;
    while (i >= 0 && i < pieces.length) {
      if (pieces.mayHaveTargets(i)) {
        final ctx = pieces.contextOf(i) ?? await pieces.bring(i);
        if (!mounted) return;
        if (ctx != null && ctx.mounted) {
          final targets = _targetsOf(i, ctx);
          var next = back ? math.min(k, targets.length) - 1 : k + 1;
          // Starts from the view: a target of the first (last) piece that lies
          // above (below) the view is not the first (last) one in view.
          if (view != null) {
            while (next >= 0 && next < targets.length) {
              final r = _onScreen(targets[next]);
              final outside =
                  r != null &&
                  (back ? r.top >= view.bottom : r.bottom <= view.top);
              if (!outside) break;
              next += back ? -1 : 1;
            }
          }
          if (next >= 0 && next < targets.length) {
            _piece = i;
            _ordinal = next;
            _show(targets[next]);
            return;
          }
        }
      }
      i += back ? -1 : 1;
      k = back ? 1 << 30 : -1;
    }
    // There is nothing more, so the keyboard moves on, as Tab would.
    reset();
    if (back) {
      widget.focusNode.previousFocus();
    } else {
      widget.focusNode.nextFocus();
    }
  }

  /// Puts the frame on [t]; the page scrolls only when [t] is not fully in
  /// view, and does so immediately (animating every press would cost frames of
  /// work).
  void _show(_Target t) {
    _ring.value = t;
    final view = _view;
    final r = _onScreen(t);
    if (view != null &&
        r != null &&
        r.top >= view.top + 8 &&
        r.bottom <= view.bottom - 8) {
      return;
    }
    // The target is out of view, so the page moves by a large step, leaving the
    // target a quarter from the edge it came in at. The next Tabs then stay in
    // view instead of scrolling a row at each press through a table of links
    // (each scroll is a frame of layout).
    final viewport = _pageViewportOver(t.box);
    final p = _position;
    if (viewport != null && p != null && r != null && view != null) {
      final down = r.top >= view.top;
      final to = viewport
          .getOffsetToReveal(t.box, down ? 0.25 : 0.75, rect: t.rect)
          .offset;
      p.jumpTo(to.clamp(p.minScrollExtent, p.maxScrollExtent));
      return;
    }
    t.box.showOnScreen(rect: t.rect.inflate(24));
  }

  /// The viewport of the page's scroll view (the lazy list of a book page, the
  /// scroll view of a «Можливості програми» page). It is found from the
  /// position of [HelpReader.controller], so that a table that scrolls sideways
  /// (its own `SingleChildScrollView`) is never mistaken for it; `null` if the
  /// page is not laid out.
  RenderAbstractViewport? get _pageViewport {
    final root = _position?.context.notificationContext?.findRenderObject();
    if (root == null) return null;
    RenderAbstractViewport? found;
    void visit(RenderObject o) {
      if (found != null) return;
      if (o is RenderAbstractViewport) {
        found = o;
        return;
      }
      o.visitChildren(visit);
    }

    visit(root);
    return found;
  }

  /// The page's viewport if [box] lies in it; `null` otherwise.
  RenderAbstractViewport? _pageViewportOver(RenderObject box) {
    final page = _pageViewport;
    if (page == null) return null;
    RenderObject? at = box;
    while (at != null) {
      final v = RenderAbstractViewport.maybeOf(at);
      if (v == null) return null;
      if (identical(v, page)) return v;
      at = (v as RenderObject).parent;
    }
    return null;
  }

  /// After a key scrolls the page, forgets a place that went out of view, so
  /// the next Tab starts in view and does not take the page back to where the
  /// reader left (PgDn, PgUp, End …).
  void _forgetIfAway() {
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted || _piece == null) return;
      final t = _current;
      final view = _view;
      // Its piece is no longer even built: it is far out of view.
      if (t == null) return reset();
      if (view == null) return;
      final r = _onScreen(t);
      if (r == null || r.bottom <= view.top || r.top >= view.bottom) reset();
    });
  }

  _Target? get _current {
    final piece = _piece;
    if (piece == null) return null;
    final ctx = widget.pieces.contextOf(piece);
    if (ctx == null) return null;
    final targets = _targetsOf(piece, ctx);
    return _ordinal >= 0 && _ordinal < targets.length
        ? targets[_ordinal]
        : null;
  }

  // ---- tables sideways ---------------------------------------------------

  bool _sideways(int sign) {
    final own = context.findRenderObject();
    if (own is! RenderBox || !own.hasSize) return false;
    final view = own.localToGlobal(Offset.zero) & own.size;
    final ringBox = _ring.value?.box;
    ScrollableState? best;
    var bestTop = double.infinity;
    void visit(Element e) {
      if (e is StatefulElement && e.state is ScrollableState) {
        final s = e.state as ScrollableState;
        if (s.position.axis == Axis.horizontal &&
            s.position.maxScrollExtent > 0) {
          final box = e.findRenderObject();
          if (box is RenderBox && box.hasSize) {
            final r = box.localToGlobal(Offset.zero) & box.size;
            if (r.overlaps(view)) {
              // The table that holds the keyboard frame wins.
              final holds =
                  ringBox != null &&
                  r.contains(ringBox.localToGlobal(Offset.zero));
              final top = holds ? -1.0 : math.max(r.top, view.top);
              if (top < bestTop) {
                bestTop = top;
                best = s;
              }
            }
          }
        }
      }
      e.visitChildren(visit);
    }

    context.visitChildElements(visit);
    final s = best;
    if (s == null) return false;
    final p = s.position;
    p.jumpTo(
      (p.pixels + sign * HelpReader.sideways).clamp(
        p.minScrollExtent,
        p.maxScrollExtent,
      ),
    );
    return true;
  }

  // ---- copying -----------------------------------------------------------

  Future<void> _copy(({String text, String what})? what) async {
    if (what == null || what.text.isEmpty) return;
    await Clipboard.setData(ClipboardData(text: what.text));
    if (mounted) {
      // The new message replaces the previous one; otherwise it would be queued
      // after it.
      showSnack(context, 'Скопійовано ${what.what}', replace: true);
    }
  }

  // ---- keys --------------------------------------------------------------

  KeyEventResult _onKey(FocusNode node, KeyEvent event) {
    if (event is! KeyDownEvent && event is! KeyRepeatEvent) {
      return KeyEventResult.ignored;
    }
    // The search field keeps its own keys (a space, the arrows): the bar
    // handles its Enter, F3 and Esc itself.
    if (_findFocus.hasFocus) return KeyEventResult.ignored;
    final k = HardwareKeyboard.instance;
    final ctrl = k.isControlPressed || k.isMetaPressed;
    final shift = k.isShiftPressed;
    final alt = k.isAltPressed;
    final key = event.logicalKey;
    if (alt) return KeyEventResult.ignored;
    KeyEventResult done(void Function() f) {
      f();
      return KeyEventResult.handled;
    }

    // The search on the page, while it is open: F3 / Shift+F3 walk its
    // matches from the text too, Esc closes it (before «Назад»).
    if (_findOpen && !ctrl) {
      if (key == LogicalKeyboardKey.f3) {
        return done(() => _findStep(back: shift));
      }
      if (key == LogicalKeyboardKey.escape && event is KeyDownEvent) {
        return done(closeFind);
      }
    }

    if (ctrl) {
      if (key == LogicalKeyboardKey.keyA && !shift) {
        _all = true;
        // On to the selection of the text: what is shown is selected.
        return KeyEventResult.ignored;
      }
      if (key == LogicalKeyboardKey.keyC && shift) {
        final piece = _current == null ? null : _piece;
        return done(() => unawaited(_copy(widget.copySection?.call(piece))));
      }
      if (key == LogicalKeyboardKey.keyC && _all) {
        return done(() => unawaited(_copy(widget.copyAll())));
      }
      if (key == LogicalKeyboardKey.home) return done(() => _edge(false));
      if (key == LogicalKeyboardKey.end) return done(() => _edge(true));
      return KeyEventResult.ignored;
    }
    if (key == LogicalKeyboardKey.tab) {
      if (!_hasMore(back: shift)) {
        reset();
        return KeyEventResult.ignored;
      }
      return done(() => unawaited(_step(back: shift)));
    }
    if (shift) {
      if (key == LogicalKeyboardKey.space) return done(() => _screen(-1));
      return KeyEventResult.ignored;
    }
    if (key == LogicalKeyboardKey.enter ||
        key == LogicalKeyboardKey.numpadEnter) {
      final t = _current;
      if (t == null) return KeyEventResult.ignored;
      return done(t.activate);
    }
    if (key == LogicalKeyboardKey.arrowUp) {
      return done(() => _by(-HelpReader.line));
    }
    if (key == LogicalKeyboardKey.arrowDown) {
      return done(() => _by(HelpReader.line));
    }
    if (key == LogicalKeyboardKey.arrowLeft) {
      return _sideways(-1) ? KeyEventResult.handled : KeyEventResult.ignored;
    }
    if (key == LogicalKeyboardKey.arrowRight) {
      return _sideways(1) ? KeyEventResult.handled : KeyEventResult.ignored;
    }
    if (key == LogicalKeyboardKey.pageUp) return done(() => _screen(-1));
    if (key == LogicalKeyboardKey.pageDown || key == LogicalKeyboardKey.space) {
      return done(() => _screen(1));
    }
    if (key == LogicalKeyboardKey.home) return done(() => _edge(false));
    if (key == LogicalKeyboardKey.end) return done(() => _edge(true));
    return KeyEventResult.ignored;
  }

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final color = scheme.primary;
    final phone = DsBreakpoint.isPhone(MediaQuery.sizeOf(context).width);
    final query = _findText.text.trim();
    return Focus(
      canRequestFocus: false,
      skipTraversal: true,
      includeSemantics: false,
      onKeyEvent: _onKey,
      child: Listener(
        behavior: HitTestBehavior.translucent,
        onPointerDown: (_) {
          _all = false;
          reset();
        },
        child: Stack(
          children: [
            // The text and the frame paint apart: moving the frame does not
            // paint the page again.
            RepaintBoundary(
              child: NotificationListener<ScrollNotification>(
                onNotification: (n) {
                  // The page itself, not a table moved sideways.
                  if (n is UserScrollNotification &&
                      n.depth == 0 &&
                      n.direction != ScrollDirection.idle) {
                    _byHand();
                  }
                  // When a table moves sideways (← →, the wheel, the search),
                  // its match highlights move with it.
                  if (n is ScrollUpdateNotification &&
                      n.depth > 0 &&
                      _findOpen &&
                      _hits.isNotEmpty) {
                    _hitsChanged.value++;
                  }
                  return false;
                },
                child: SelectionArea(
                  focusNode: widget.focusNode,
                  child: widget.child,
                ),
              ),
            ),
            Positioned.fill(
              child: IgnorePointer(
                child: CustomPaint(
                  key: _findPaintKey,
                  painter: _FindPainter(
                    reader: this,
                    paintKey: _findPaintKey,
                    scheme: scheme,
                    repaint: Listenable.merge([
                      _hitsChanged,
                      widget.controller,
                    ]),
                  ),
                ),
              ),
            ),
            Positioned.fill(
              child: IgnorePointer(
                child: CustomPaint(
                  key: _paintKey,
                  painter: _RingPainter(
                    ring: _ring,
                    paintKey: _paintKey,
                    color: color,
                    focus: widget.focusNode,
                    repaint: Listenable.merge([
                      _ring,
                      widget.controller,
                      widget.focusNode,
                    ]),
                  ),
                ),
              ),
            ),
            if (_findOpen)
              Positioned(
                top: DsSpace.sm,
                right: phone ? DsPage.gutter : DsSpace.xl,
                left: phone ? DsPage.gutter : null,
                child: HelpFindBar(
                  controller: _findText,
                  focusNode: _findFocus,
                  found: query.isEmpty ? null : (at: _match + 1, total: _total),
                  onChanged: _onFindChanged,
                  onNext: () => _findStep(back: false),
                  onPrevious: () => _findStep(back: true),
                  onClose: closeFind,
                ),
              ),
          ],
        ),
      ),
    );
  }

  final _findPaintKey = GlobalKey();
}

/// How far below the top of the view a match must be to be seen, because the
/// search bar lies over the top of the text.
const double helpFindClearance = 56;

/// A match drawn: its range in the text of [paragraph].
class _Hit {
  _Hit(this.paragraph, this.start, this.end, this.clip, this.table);

  final RenderParagraph paragraph;
  final int start;
  final int end;

  /// The viewport of the sideways-scrolling table around it, so that a match
  /// moved out of the table is not drawn over the page beside it.
  final RenderBox? clip;

  /// That table's horizontal scroll position: the search uses it to move to the
  /// match.
  final ScrollPosition? table;

  /// The boxes of its letters, merged into one rectangle per line.
  List<Rect> get lines {
    final out = <Rect>[];
    for (final b in paragraph.getBoxesForSelection(
      TextSelection(baseOffset: start, extentOffset: end),
    )) {
      final r = b.toRect();
      final same = out.indexWhere((l) => (l.top - r.top).abs() < 1);
      if (same < 0) {
        out.add(r);
      } else {
        out[same] = out[same].expandToInclude(r);
      }
    }
    return out;
  }

  /// Its rectangle in its paragraph.
  Rect get rect {
    final l = lines;
    return l.isEmpty ? Rect.zero : l.reduce((a, b) => a.expandToInclude(b));
  }
}

/// The matches of [pattern] in the text drawn under [context]: every paragraph
/// in reading order, without the buttons of the text ([ReaderAction]). A
/// paragraph in a sideways-scrolling table (a horizontal `Scrollable` inside
/// the viewport of page [page]) carries the table's viewport and position.
List<_Hit> _hitsIn(
  BuildContext context,
  FindPattern pattern,
  RenderAbstractViewport? page,
) {
  final out = <_Hit>[];
  void visit(Element e, ScrollPosition? table) {
    final w = e.widget;
    if (w is ReaderAction) return;
    if (e is StatefulElement && e.state is ScrollableState) {
      final position = (e.state as ScrollableState).position;
      if (position.axis == Axis.horizontal) table = position;
    }
    if (w is RichText) {
      final p = e.renderObject;
      if (p is RenderParagraph && p.attached) {
        final text = p.text.toPlainText(includeSemanticsLabels: false);
        final ranges = pattern.rangesIn(text);
        if (ranges.isNotEmpty) {
          final v = RenderAbstractViewport.maybeOf(p);
          final clip = table != null && v is RenderBox && !identical(v, page)
              ? v as RenderBox
              : null;
          for (final (a, b) in ranges) {
            out.add(_Hit(p, a, b, clip, clip == null ? null : table));
          }
        }
      }
      return;
    }
    e.visitChildren((c) => visit(c, table));
  }

  context.visitChildElements((c) => visit(c, null));
  return out;
}

/// Paints the highlights of the on-page search matches ([DsFind]).
class _FindPainter extends CustomPainter {
  _FindPainter({
    required this.reader,
    required this.paintKey,
    required this.scheme,
    required Listenable repaint,
  }) : super(repaint: repaint);

  final HelpReaderState reader;
  final GlobalKey paintKey;
  final ColorScheme scheme;

  @override
  void paint(Canvas canvas, Size size) {
    final own = paintKey.currentContext?.findRenderObject();
    if (!reader._findOpen || own is! RenderBox || !own.attached) return;
    final current = reader._currentHit;
    final fill = Paint()..color = DsFind.match(scheme);
    final strong = Paint()..color = DsFind.current(scheme);
    final edge = Paint()
      ..style = PaintingStyle.stroke
      ..strokeWidth = DsFind.currentEdge
      ..color = DsFind.currentFrame(scheme);
    final bounds = Offset.zero & size;
    for (final hits in reader._hits.values) {
      for (final h in hits) {
        if (!h.paragraph.attached) continue;
        var visible = bounds;
        final clip = h.clip;
        if (clip != null && clip.attached && clip.hasSize) {
          final topLeft = own.globalToLocal(clip.localToGlobal(Offset.zero));
          visible = visible.intersect(topLeft & clip.size);
        }
        if (visible.isEmpty) continue;
        final isCurrent = identical(h, current);
        for (final r in h.lines) {
          final topLeft = own.globalToLocal(
            h.paragraph.localToGlobal(r.topLeft),
          );
          final box = (topLeft & r.size).inflate(DsFind.pad);
          if (!box.overlaps(visible)) continue;
          canvas
            ..save()
            ..clipRect(visible);
          final rrect = RRect.fromRectAndRadius(
            box,
            const Radius.circular(DsSpace.xxs),
          );
          canvas.drawRRect(rrect, isCurrent ? strong : fill);
          if (isCurrent) canvas.drawRRect(rrect, edge);
          canvas.restore();
        }
      }
    }
  }

  @override
  bool shouldRepaint(_FindPainter old) => true;
}

/// The frame around the link or button that the keyboard is on.
class _RingPainter extends CustomPainter {
  _RingPainter({
    required this.ring,
    required this.paintKey,
    required this.color,
    required this.focus,
    required Listenable repaint,
  }) : super(repaint: repaint);

  /// The frame is drawn while the text has the keyboard. The place is kept when
  /// the keyboard goes elsewhere (a link followed and «Назад»).
  final FocusNode focus;
  final ValueNotifier<_Target?> ring;
  final GlobalKey paintKey;
  final Color color;

  @override
  void paint(Canvas canvas, Size size) {
    final t = ring.value;
    final own = paintKey.currentContext?.findRenderObject();
    if (t == null ||
        !focus.hasFocus ||
        own is! RenderBox ||
        !t.box.attached ||
        !own.attached) {
      return;
    }
    final paint = Paint()
      ..style = PaintingStyle.stroke
      ..strokeWidth = 2
      ..color = color;
    // One frame a line of a link that wraps.
    for (final r in t.frames) {
      if (r.isEmpty) continue;
      final topLeft = own.globalToLocal(t.box.localToGlobal(r.topLeft));
      canvas.drawRRect(
        RRect.fromRectAndRadius(
          (topLeft & r.size).inflate(3),
          const Radius.circular(DsSpace.xs),
        ),
        paint,
      );
    }
  }

  @override
  bool shouldRepaint(_RingPainter old) => true;
}
