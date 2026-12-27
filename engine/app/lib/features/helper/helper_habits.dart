import 'dart:async';
import 'dart:convert';

import 'package:flutter/foundation.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/json.dart';
import '../../core/providers.dart';
import '../auth/auth_controller.dart';

/// How a person keeps the helper at the edge of the page, on this device.
@immutable
final class HelperHabits {
  /// The hint in which the helper says who it is.
  static const hello = 'tip.hello';

  const HelperHabits({
    this.hidden = false,
    this.silent = false,
    this.place = usualPlace,
    this.shown = const {},
    this.muted = const {},
  });

  factory HelperHabits.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return HelperHabits(
      hidden: r.boolOr('hidden', false),
      silent: r.boolOr('silent', false),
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
    );
  }

  /// Low on the page, but above the totals and the buttons at its bottom.
  static const usualPlace = 0.8;

  /// Not at the edge of the page: only the button on the top bar.
  final bool hidden;

  /// Never speaks first.
  final bool silent;

  /// How low it is: from 0 (the top of the page) to 1 (the bottom).
  final double place;

  /// What it has already said: the key of a hint and the day.
  final Map<String, String> shown;

  /// What it does not say any more.
  final Set<String> muted;

  HelperHabits copyWith({
    bool? hidden,
    bool? silent,
    double? place,
    Map<String, String>? shown,
    Set<String>? muted,
  }) => HelperHabits(
    hidden: hidden ?? this.hidden,
    silent: silent ?? this.silent,
    place: place ?? this.place,
    shown: shown ?? this.shown,
    muted: muted ?? this.muted,
  );

  JsonMap toJson() => {
    if (hidden) 'hidden': true,
    if (silent) 'silent': true,
    if (place != usualPlace) 'place': place,
    if (shown.isNotEmpty) 'shown': shown,
    if (muted.isNotEmpty) 'muted': muted.toList(),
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

  void silence({required bool silent}) => _put(state.copyWith(silent: silent));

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
