import 'dart:math' as math;
import 'dart:ui' show lerpDouble;

import 'package:flutter/foundation.dart';

/// What the face of the helper says.
enum AvatarMood {
  /// Waits for a question.
  calm,

  /// The person is writing: it looks down at the field.
  listening,

  /// Works on an answer: its eyes go along the lines.
  thinking,

  /// The answer is there.
  pleased,

  /// Something went wrong: a refusal of the program or no answer.
  concerned,

  /// It has thought of something and says it first.
  idea,

  /// It asks back: the question can be understood in more than one way.
  unsure,

  /// There is no connection: it cannot answer now.
  away,
}

/// The face in numbers: everything that moves, so any two faces have one
/// between them.
@immutable
final class AvatarFace {
  const AvatarFace({
    this.lookX = 0,
    this.lookY = 0,
    this.eyes = 1,
    this.joy = 0,
    this.smile = 0,
    this.open = 0,
    this.width = 1,
    this.tilt = 0,
    this.browLeft = 0,
    this.browRight = 0,
    this.worry = 0,
    this.blush = 0.35,
    this.lift = 0,
    this.arm = 0,
    this.wave = 0,
    this.ring = 0,
    this.turn = 0,
    this.thinks = 0,
    this.step = 0,
    this.cheers = 0,
    this.warns = 0,
    this.shines = 0,
    this.asks = 0,
    this.fades = 0,
  });

  factory AvatarFace.of(AvatarMood mood) => switch (mood) {
    AvatarMood.calm => const AvatarFace(smile: 0.6),
    AvatarMood.listening => const AvatarFace(
      lookY: 0.9,
      smile: 0.4,
      width: 0.9,
      tilt: 5,
      browLeft: 0.6,
      browRight: 0.6,
      ring: 1,
    ),
    AvatarMood.thinking => const AvatarFace(
      lookX: -0.7,
      lookY: -0.7,
      smile: 0.1,
      width: 0.65,
      tilt: -4,
      browLeft: -0.2,
      browRight: 0.8,
      ring: 0.28,
      thinks: 1,
    ),
    AvatarMood.pleased => const AvatarFace(
      joy: 1,
      smile: 1,
      open: 0.3,
      width: 1.2,
      tilt: -3,
      browLeft: 0.5,
      browRight: 0.5,
      blush: 0.55,
      ring: 1,
      cheers: 1,
    ),
    AvatarMood.concerned => const AvatarFace(
      lookY: 0.3,
      eyes: 0.85,
      smile: -0.45,
      width: 0.8,
      browLeft: 0.2,
      browRight: 0.2,
      worry: 1,
      warns: 1,
    ),
    AvatarMood.idea => const AvatarFace(
      lookX: -0.5,
      lookY: -0.5,
      smile: 0.9,
      open: 0.25,
      width: 1.1,
      tilt: 4,
      browLeft: 0.9,
      browRight: 0.9,
      blush: 0.45,
      shines: 1,
    ),
    AvatarMood.unsure => const AvatarFace(
      lookX: -0.3,
      lookY: -0.2,
      smile: 0.15,
      width: 0.7,
      tilt: 7,
      browLeft: 1,
      browRight: -0.1,
      asks: 1,
    ),
    AvatarMood.away => const AvatarFace(
      lookY: 0.6,
      eyes: 0.45,
      smile: -0.1,
      width: 0.8,
      tilt: 3,
      blush: 0,
      fades: 1,
    ),
  };

  /// Where it looks: from -1 (left, up) to 1 (right, down).
  final double lookX;
  final double lookY;

  /// How open the eyes are.
  final double eyes;

  /// The eyes laugh: at 1 they are two arcs.
  final double joy;

  /// The bend of the mouth: 1 is a smile, -1 its opposite.
  final double smile;

  /// How open the mouth is, and how wide.
  final double open;
  final double width;

  /// The tilt of the head, in degrees.
  final double tilt;

  /// How high the brows are, and how far they are drawn together.
  final double browLeft;
  final double browRight;
  final double worry;

  final double blush;

  /// How far a breath lifts the shoulders.
  final double lift;

  /// How far the hand is raised, and its angle in degrees while it waves.
  final double arm;
  final double wave;

  /// How much of the ring round the picture is drawn, and its turn.
  final double ring;
  final double turn;

  /// How well the marks beside the head are seen: a cloud with three dots while
  /// it thinks (one of them darker, by [step] from 0 to 1), rays when the answer
  /// is there, «!» when something is wrong.
  final double thinks;
  final double step;
  final double cheers;
  final double warns;

  /// A lamp of an idea, and «?» when it asks back.
  final double shines;
  final double asks;

  /// How much of the colour is gone: there is no connection.
  final double fades;

  List<double> get _numbers => [
    lookX,
    lookY,
    eyes,
    joy,
    smile,
    open,
    width,
    tilt,
    browLeft,
    browRight,
    worry,
    blush,
    lift,
    arm,
    wave,
    ring,
    turn,
    thinks,
    step,
    cheers,
    warns,
    shines,
    asks,
    fades,
  ];

  /// The face between [a] and [b]. The eyes close halfway: a change of the
  /// expression comes with a blink.
  static AvatarFace lerp(AvatarFace a, AvatarFace b, double t) {
    if (t <= 0) return a;
    if (t >= 1) return b;
    double at(double Function(AvatarFace) of) => lerpDouble(of(a), of(b), t)!;
    return AvatarFace(
      lookX: at((f) => f.lookX),
      lookY: at((f) => f.lookY),
      eyes: at((f) => f.eyes) * (1 - math.sin(math.pi * t)),
      joy: at((f) => f.joy),
      smile: at((f) => f.smile),
      open: at((f) => f.open),
      width: at((f) => f.width),
      tilt: at((f) => f.tilt),
      browLeft: at((f) => f.browLeft),
      browRight: at((f) => f.browRight),
      worry: at((f) => f.worry),
      blush: at((f) => f.blush),
      lift: at((f) => f.lift),
      arm: at((f) => f.arm),
      wave: at((f) => f.wave),
      ring: at((f) => f.ring),
      turn: at((f) => f.turn),
      thinks: at((f) => f.thinks),
      step: at((f) => f.step),
      cheers: at((f) => f.cheers),
      warns: at((f) => f.warns),
      shines: at((f) => f.shines),
      asks: at((f) => f.asks),
      fades: at((f) => f.fades),
    );
  }

  AvatarFace copyWith({
    double? lookX,
    double? lookY,
    double? eyes,
    double? joy,
    double? smile,
    double? open,
    double? width,
    double? tilt,
    double? blush,
    double? lift,
    double? arm,
    double? wave,
    double? ring,
    double? turn,
    double? step,
  }) => AvatarFace(
    lookX: lookX ?? this.lookX,
    lookY: lookY ?? this.lookY,
    eyes: eyes ?? this.eyes,
    joy: joy ?? this.joy,
    smile: smile ?? this.smile,
    open: open ?? this.open,
    width: width ?? this.width,
    tilt: tilt ?? this.tilt,
    browLeft: browLeft,
    browRight: browRight,
    worry: worry,
    blush: blush ?? this.blush,
    lift: lift ?? this.lift,
    arm: arm ?? this.arm,
    wave: wave ?? this.wave,
    ring: ring ?? this.ring,
    turn: turn ?? this.turn,
    thinks: thinks,
    step: step ?? this.step,
    cheers: cheers,
    warns: warns,
    shines: shines,
    asks: asks,
    fades: fades,
  );

  /// The face of a picture that does not move: a part of the ring would look
  /// like one that got stuck, so it is whole.
  AvatarFace get atRest => ring == 0 ? this : copyWith(ring: 1);

  /// The eyes closed and opened again, [t] from 0 to 1.
  AvatarFace blinking(double t) =>
      copyWith(eyes: eyes * (1 - math.sin(math.pi * t)));

  /// A breath, [t] from 0 to 1, with what else falls within the [n]th one: a
  /// blink in each, sometimes two, and in every other a glance aside, at the
  /// page or at the field.
  AvatarFace breathing(double t, int n) {
    final sway = n.isEven ? 1.0 : -1.0;
    final glance = n.isEven ? 0.0 : _held(t, from: 0.16, to: 0.84);
    final aside = n % 4 == 1 ? (x: -1.0, y: 0.1) : (x: 0.5, y: 0.8);
    var face = copyWith(
      lift: (1 - math.cos(2 * math.pi * t)) / 2,
      tilt: tilt + 1.4 * sway * math.sin(2 * math.pi * t),
      lookX: lerpDouble(lookX, aside.x, glance),
      lookY: lerpDouble(lookY, aside.y, glance),
    );
    for (final at in [0.46, if (n % 3 == 2) 0.56]) {
      final blink = (t - at) / _blinkOfBreath;
      if (blink > 0 && blink < 1) face = face.blinking(blink);
    }
    return face;
  }

  /// A greeting, [t] from 0 to 1: the hand comes up, waves and goes down, with
  /// a wide smile.
  AvatarFace greeting(double t) {
    final up = _held(t, from: 0.02, to: 0.98, ease: 0.16);
    return copyWith(
      arm: up,
      wave: up * 13 * math.sin(3 * 2 * math.pi * t),
      joy: lerpDouble(joy, 1, up),
      smile: lerpDouble(smile, 1, up),
      open: lerpDouble(open, 0.55, up),
      width: lerpDouble(width, 1.15, up),
      tilt: lerpDouble(tilt, -5, up),
      blush: lerpDouble(blush, 0.55, up),
    );
  }

  /// The words of an answer, [t] from 0 to 1: the mouth opens and closes and the
  /// head nods a little.
  AvatarFace talking(double t) {
    final on = _held(t, from: 0, to: 1, ease: 0.1);
    // Two waves of different length: syllables, not a metronome.
    final word =
        (math.sin(2 * math.pi * 7 * t) + math.sin(2 * math.pi * 4.5 * t)).abs();
    return copyWith(
      open: lerpDouble(open, 0.15 + 0.4 * word, on),
      width: lerpDouble(width, 1, on),
      tilt: tilt + on * 2 * math.sin(2 * math.pi * 2 * t),
      lift: lift + on * 0.35 * word,
      joy: lerpDouble(joy, 0, on),
    );
  }

  /// The head shaken: «no», [t] from 0 to 1.
  AvatarFace shaking(double t) {
    final wide = (1 - t) * math.sin(2 * math.pi * 2 * t);
    return copyWith(tilt: tilt + 5 * wide, lookX: lookX + 0.8 * wide);
  }

  /// The work on an answer, [t] from 0 to 1 for one turn of the ring: the eyes
  /// go along two lines, slowly there and fast back.
  AvatarFace working(double t) {
    const back = 0.8;
    final line = (2 * t) % 1;
    final along = line < back ? line / back : (1 - line) / (1 - back);
    return copyWith(lookX: lookX + 1.4 * along, turn: t, step: line);
  }

  /// The part of a breath a blink takes.
  static const _blinkOfBreath = 0.075;

  /// From 0 to 1 at [from], held there, and back to 0 at [to]; each way takes
  /// [ease].
  static double _held(
    double t, {
    required double from,
    required double to,
    double ease = 0.09,
  }) {
    final x = (math.min(t - from, to - t) / ease).clamp(0.0, 1.0);
    return x * x * (3 - 2 * x);
  }

  @override
  bool operator ==(Object other) =>
      other is AvatarFace && listEquals(other._numbers, _numbers);

  @override
  int get hashCode => Object.hashAll(_numbers);
}
