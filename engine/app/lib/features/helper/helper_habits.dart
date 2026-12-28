import 'dart:async';
import 'dart:convert';

import 'package:flutter/foundation.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/json.dart';
import '../../core/providers.dart';
import '../auth/auth_controller.dart';

/// How much the helper says first.
enum HelperLevel {
  all('Підказувати корисне'),

  /// Only what is overdue or has failed.
  important('Нагадувати лише про термінове'),
  none('Не підказувати першим');

  const HelperLevel(this.label);

  final String label;
}

/// The time of the person; tests give their own.
final helperClockProvider = Provider<DateTime Function()>(
  (ref) => DateTime.now,
);

/// How a person keeps the helper on the page, on this device.
@immutable
final class HelperHabits {
  /// The hint in which the helper says who it is.
  static const hello = 'tip.hello';

  const HelperHabits({
    this.hidden = false,
    this.level = HelperLevel.all,
    this.place = usualPlace,
    this.shown = const {},
    this.muted = const {},
    this.said = 0,
    this.saidOn = '',
    this.later = const {},
    this.rests = const {},
  });

  factory HelperHabits.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return HelperHabits(
      hidden: r.boolOr('hidden', false),
      level: r.boolOr('silent', false)
          ? HelperLevel.none
          : HelperLevel.values
                    .where((l) => l.name == r.optString('level'))
                    .firstOrNull ??
                HelperLevel.all,
      place: switch (json['place']) {
        final num n when n >= 0 && n <= 1 => n.toDouble(),
        _ => usualPlace,
      },
      shown: {
        for (final e
            in (r.optMap('shown') ?? const <String, Object?>{}).entries)
          if (e.value case final String day) e.key: day,
      },
      muted: {...r.stringList('muted')},
      said: r.intOr('said', 0),
      saidOn: r.stringOr('saidOn', ''),
      later: {
        for (final e
            in (r.optMap('later') ?? const <String, Object?>{}).entries)
          if (e.value case final int times) e.key: times,
      },
      rests: {
        for (final e
            in (r.optMap('rests') ?? const <String, Object?>{}).entries)
          if (e.value case final String day) e.key: day,
      },
    );
  }

  /// The corner of the page.
  static const usualPlace = 1.0;

  /// Put off so many times in a row, a hint rests for [restDays].
  static const mostLater = 2;
  static const restDays = 7;

  /// Not on the page: only the button on the top bar.
  final bool hidden;

  /// How much it says first.
  final HelperLevel level;

  /// How low it is: from 0 (the top of the page) to 1 (the bottom).
  final double place;

  /// What it has already said: the key of a hint and the day.
  final Map<String, String> shown;

  /// What it does not say any more.
  final Set<String> muted;

  /// How many times it spoke first on the day [saidOn].
  final int said;
  final String saidOn;

  /// How many times in a row a hint was put off, by its key.
  final Map<String, int> later;

  /// The hints that rest, by their keys: the day before which each says
  /// nothing.
  final Map<String, String> rests;

  int saidThatDay(String day) => saidOn == day ? said : 0;

  /// Whether the hint [key] may be said on [day] (`2026-03-14`).
  bool allows(String key, String day) =>
      !muted.contains(key) &&
      shown[key] != day &&
      (rests[key]?.compareTo(day) ?? 0) <= 0;

  HelperHabits copyWith({
    bool? hidden,
    HelperLevel? level,
    double? place,
    Map<String, String>? shown,
    Set<String>? muted,
    int? said,
    String? saidOn,
    Map<String, int>? later,
    Map<String, String>? rests,
  }) => HelperHabits(
    hidden: hidden ?? this.hidden,
    level: level ?? this.level,
    place: place ?? this.place,
    shown: shown ?? this.shown,
    muted: muted ?? this.muted,
    said: said ?? this.said,
    saidOn: saidOn ?? this.saidOn,
    later: later ?? this.later,
    rests: rests ?? this.rests,
  );

  JsonMap toJson() => {
    if (hidden) 'hidden': true,
    if (level != HelperLevel.all) 'level': level.name,
    if (place != usualPlace) 'place': place,
    if (shown.isNotEmpty) 'shown': shown,
    if (muted.isNotEmpty) 'muted': muted.toList(),
    if (said > 0) ...{'said': said, 'saidOn': saidOn},
    if (later.isNotEmpty) 'later': later,
    if (rests.isNotEmpty) 'rests': rests,
  };
}

/// The habits of the person who is signed in, kept in the browser for each
/// server and person, like the consent.
final helperHabitsProvider =
    NotifierProvider<HelperHabitsNotifier, HelperHabits>(
      HelperHabitsNotifier.new,
    );

class HelperHabitsNotifier extends Notifier<HelperHabits> {
  String get _key {
    final person = ref.read(currentUserProvider)?.id ?? '';
    return 'helper.habits.$person@${ref.read(serverUrlProvider)}';
  }

  @override
  HelperHabits build() {
    ref
      ..watch(currentUserProvider.select((u) => u?.id))
      ..watch(serverUrlProvider);
    final saved = ref.watch(keyValueStoreProvider).getString(_key);
    if (saved == null) return const HelperHabits();
    try {
      return HelperHabits.fromJson(asJsonMap(jsonDecode(saved)));
    } on Object {
      // Written by another version or by hand.
      return const HelperHabits();
    }
  }

  void _put(HelperHabits habits) {
    state = habits;
    unawaited(
      ref.read(keyValueStoreProvider).setString(_key, jsonEncode(habits)),
    );
  }

  void hide({required bool hidden}) => _put(state.copyWith(hidden: hidden));

  void speak(HelperLevel level) => _put(state.copyWith(level: level));

  /// The helper spoke first on [day].
  void speaks(String day) =>
      _put(state.copyWith(said: state.saidThatDay(day) + 1, saidOn: day));

  /// The hint [key] was put off on [day]; the second time in a row it rests for
  /// some days.
  void putOff(String key, DateTime day) {
    final times = (state.later[key] ?? 0) + 1;
    final rests = times >= HelperHabits.mostLater;
    _put(
      state.copyWith(
        later: {
          for (final e in state.later.entries)
            if (e.key != key) e.key: e.value,
          if (!rests) key: times,
        },
        rests: rests
            ? {
                ...state.rests,
                key: DateTime.utc(
                  day.year,
                  day.month,
                  day.day + HelperHabits.restDays,
                ).toIso8601String().substring(0, 10),
              }
            : null,
      ),
    );
  }

  /// The hint [key] was of use: it does not rest.
  void useful(String key) {
    if (!state.later.containsKey(key)) return;
    _put(state.copyWith(later: {...state.later}..remove(key)));
  }

  void move(double place) => _put(state.copyWith(place: place.clamp(0, 1)));

  /// The hint [key] was shown on [day]: not again that day. The days before are
  /// forgotten.
  void show(String key, String day) => _put(
    state.copyWith(
      shown: {
        for (final e in state.shown.entries)
          if (e.value == day) e.key: day,
        key: day,
      },
    ),
  );

  /// The hint [key] is not shown any more.
  void mute(String key) {
    if (state.muted.contains(key)) return;
    _put(state.copyWith(muted: {...state.muted, key}));
  }

  /// The person has opened the panel: the helper need not say who it is.
  void met() => mute(HelperHabits.hello);
}
