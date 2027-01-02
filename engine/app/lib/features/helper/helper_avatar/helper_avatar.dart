import 'dart:async';

import 'package:material_ui/material_ui.dart';

import '../../../core/ui/ds/ds.dart';
import 'avatar_face.dart';
import 'avatar_painter.dart';

export 'avatar_face.dart' show AvatarMood;
export 'avatar_painter.dart' show AvatarSign;

/// The helper as a person: a colleague with round glasses, who breathes, blinks, glances at the page and answers what happens
/// with the face ([mood]).
///
/// It is a picture for the eyes only; what it does is always said in words
/// beside it, so a screen reader passes it by. Between the breaths it lies
/// still, and the window has nothing to draw. With «less motion» and when it is
/// [still] only the expression changes, at once.
class HelperAvatar extends StatefulWidget {
  const HelperAvatar({
    super.key,
    required this.size,
    this.mood = AvatarMood.calm,
    this.greets = false,
    this.still = false,
    this.rests = false,
    this.sign,
    this.disc = true,
  });

  /// The size beside a conversation: the head. From here to [large] the picture
  /// moves back until the shoulders and the hand are seen.
  static const small = 56.0;
  static const large = 104.0;

  final double size;
  final AvatarMood mood;

  /// Waves its hand when it appears, and when this becomes true.
  final bool greets;

  /// Shows the [mood] without any motion.
  final bool still;

  /// Only blinks now and then, whatever its size: it is beside somebody's work.
  final bool rests;

  /// The dot beside the picture; `null` for none.
  final AvatarSign? sign;

  /// On its own disc; without it the character stands on what is behind, as in
  /// the head of the window.
  final bool disc;

  @override
  State<HelperAvatar> createState() => _HelperAvatarState();
}

/// What the avatar does once and then no more.
enum _Moment { greeting, talking, shaking }

class _HelperAvatarState extends State<HelperAvatar>
    with TickerProviderStateMixin {
  /// From one expression to another.
  late final _change = AnimationController(
    vsync: this,
    duration: DsDuration.avatarMood,
    value: 1,
  );

  /// A breath, or a blink alone when the avatar is small.
  late final _breath = AnimationController(
    vsync: this,
    duration: DsDuration.avatarBreath,
  )..addStatusListener(_breathed);

  /// The [_moment].
  late final _once = AnimationController(
    vsync: this,
    duration: DsDuration.avatarWave,
  );

  /// The ring and the eyes while it works on an answer.
  late final _work = AnimationController(
    vsync: this,
    duration: DsDuration.avatarWork,
  );

  late AvatarFace _from = AvatarFace.of(widget.mood);
  late AvatarFace _to = _from;
  _Moment? _moment;

  /// The pause before the next breath.
  Timer? _pause;

  /// The breaths so far, and those since something last happened.
  int _breaths = 0;
  int _quiet = 0;

  /// After so many breaths with nothing new the pauses are longer.
  static const _awake = 12;

  @override
  void initState() {
    super.initState();
    if (widget.greets) _moment = _Moment.greeting;
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _live();
    if (_moment != null && _once.value == 0) _begin(_moment);
  }

  @override
  void didUpdateWidget(HelperAvatar old) {
    super.didUpdateWidget(old);
    if (old.mood != widget.mood) {
      _from = _face;
      _to = AvatarFace.of(widget.mood);
      _quiet = 0;
      _change.value = _moves ? 0 : 1;
      if (_moves) unawaited(_change.forward());
      _begin(switch (widget.mood) {
        AvatarMood.pleased => _Moment.talking,
        AvatarMood.unsure => _Moment.talking,
        AvatarMood.concerned => _Moment.shaking,
        AvatarMood.calm ||
        AvatarMood.listening ||
        AvatarMood.thinking ||
        AvatarMood.idea ||
        AvatarMood.away => null,
      });
    }
    if (widget.greets && !old.greets) _begin(_Moment.greeting);
    _live();
  }

  @override
  void dispose() {
    _pause?.cancel();
    _change.dispose();
    _breath.dispose();
    _once.dispose();
    _work.dispose();
    super.dispose();
  }

  bool get _moves => !widget.still && !DsMotion.reduced(context);

  /// A breath is seen from this size on; a smaller avatar only blinks.
  bool get _breathes => widget.size >= AvatarPainter.apart && !widget.rests;

  void _begin(_Moment? moment) {
    _moment = _moves ? moment : null;
    _once.stop();
    if (_moment == null) return;
    _once.duration = switch (moment!) {
      _Moment.greeting => DsDuration.avatarWave,
      _Moment.talking => DsDuration.avatarTalk,
      _Moment.shaking => DsDuration.avatarShake,
    };
    unawaited(_once.forward(from: 0));
  }

  /// Starts and stops what goes on by itself.
  void _live() {
    if (!_moves) {
      _pause?.cancel();
      _pause = null;
      _breath.value = 0;
    } else if (_pause == null && !_breath.isAnimating) {
      _rest();
    }
    final works = _moves && widget.mood == AvatarMood.thinking;
    if (works && !_work.isAnimating) {
      unawaited(_work.repeat());
    } else if (!works && _work.isAnimating) {
      _work.value = 0;
    }
  }

  void _breathed(AnimationStatus status) {
    if (!status.isCompleted) return;
    _breaths++;
    _quiet++;
    _rest();
  }

  void _rest() {
    final pause = _breathes && _quiet < _awake
        ? DsDuration.avatarPause
        : DsDuration.avatarLongPause;
    _pause = Timer(pause, () {
      _pause = null;
      _breath.duration = _breathes
          ? DsDuration.avatarBreath
          : DsDuration.avatarBlink;
      unawaited(_breath.forward(from: 0));
    });
  }

  AvatarFace get _face {
    if (!_moves) return _to.atRest;
    var face = AvatarFace.lerp(
      _from,
      _to,
      DsMotion.standard.transform(_change.value),
    );
    if (_work.isAnimating) face = face.working(_work.value);
    if (_breath.isAnimating) {
      face = _breathes
          ? face.breathing(_breath.value, _breaths)
          : face.blinking(_breath.value);
    }
    if (!_once.isAnimating) return face;
    return switch (_moment) {
      _Moment.greeting => face.greeting(_once.value),
      _Moment.talking => face.talking(_once.value),
      _Moment.shaking => face.shaking(_once.value),
      null => face,
    };
  }

  /// The ring is as dark or as light as the icons around it: ink on paper, and
  /// paper on the ink of the top bar.
  static Color _ringOf(BuildContext context) {
    final colors = DsColors.of(context);
    final icons = IconTheme.of(context).color?.computeLuminance();
    if (icons == null) return colors.aiMark;
    double from(Color c) => (c.computeLuminance() - icons).abs();
    return from(colors.onAiMark) < from(colors.aiMark)
        ? colors.onAiMark
        : colors.aiMark;
  }

  /// The colours of the open section as they are in the brand book, in every
  /// theme: they belong to the picture. A theme with one look for all the
  /// sections keeps one picture too.
  static DsSection _sectionOf(BuildContext context) {
    final colors = DsSections.maybeOf(context);
    final same =
        colors == null ||
        colors.desk.band == colors.of(DsSectionKind.sales).band;
    return VirnoTheme.sections.of(
      same ? DsSectionKind.desk : DsSectionScope.of(context),
    );
  }

  @override
  Widget build(BuildContext context) {
    final ring = _ringOf(context);
    final section = _sectionOf(context);
    final bust = widget.disc
        ? (widget.size - HelperAvatar.small) /
              (HelperAvatar.large - HelperAvatar.small)
        : 1.0;
    return ExcludeSemantics(
      child: RepaintBoundary(
        child: AnimatedBuilder(
          animation: Listenable.merge([_change, _breath, _once, _work]),
          builder: (context, _) => CustomPaint(
            size: Size.square(widget.size),
            painter: AvatarPainter(
              face: _face,
              ring: ring,
              bust: bust.clamp(0, 1),
              section: section,
              disc: widget.disc,
              sign: widget.sign,
            ),
          ),
        ),
      ),
    );
  }
}
