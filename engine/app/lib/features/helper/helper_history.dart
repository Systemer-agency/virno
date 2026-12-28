import 'dart:async';
import 'dart:convert';

import 'package:flutter/foundation.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/json.dart';
import '../../core/providers.dart';
import '../auth/auth_controller.dart';

/// One thing said in a kept conversation: a question with the names of its
/// files, or an answer with what was read for it.
@immutable
final class TalkLine {
  const TalkLine.question(this.text, {this.details = const []}) : asked = true;
  const TalkLine.answer(this.text, {this.details = const []}) : asked = false;

  factory TalkLine.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final details = r.stringList('d');
    return r.optString('q') != null
        ? TalkLine.question(r.requireString('q'), details: details)
        : TalkLine.answer(r.requireString('a'), details: details);
  }

  final bool asked;
  final String text;

  /// The files of a question, the sources of an answer.
  final List<String> details;

  JsonMap toJson() => {
    asked ? 'q' : 'a': text,
    if (details.isNotEmpty) 'd': details,
  };
}

/// A conversation kept on this device.
@immutable
final class HelperTalk {
  const HelperTalk({
    required this.id,
    required this.at,
    required this.lines,
    this.data = false,
  });

  factory HelperTalk.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return HelperTalk(
      id: r.requireString('id'),
      at: DateTime.parse(r.requireString('at')).toLocal(),
      data: r.boolOr('data', false),
      lines: [for (final l in r.mapList('lines')) TalkLine.fromJson(l)],
    );
  }

  final String id;

  /// When something was last said in it.
  final DateTime at;

  /// The helper could read the base in it.
  final bool data;
  final List<TalkLine> lines;

  static const _longestTitle = 80;

  /// The first words of the person, or the files they came with.
  String get title {
    final first = lines.where((l) => l.asked).firstOrNull;
    if (first == null) return 'Розмова';
    final text = first.text.replaceAll(RegExp(r'\s+'), ' ').trim();
    final title = text.isEmpty ? first.details.join(', ') : text;
    return title.runes.length <= _longestTitle
        ? title
        : '${String.fromCharCodes(title.runes.take(_longestTitle))}…';
  }

  JsonMap toJson() => {
    'id': id,
    'at': at.toUtc().toIso8601String(),
    if (data) 'data': true,
    'lines': [for (final l in lines) l.toJson()],
  };
}

/// The conversations of the person who is signed in, the newest first. They are
/// on this device only, for each server and person apart: the server keeps
/// none.
final helperHistoryProvider = NotifierProvider<HelperHistory, List<HelperTalk>>(
  HelperHistory.new,
);

class HelperHistory extends Notifier<List<HelperTalk>> {
  static const mostTalks = 50;
  static const mostLines = 60;

  /// The room in the store of the browser, which all the program shares.
  static const mostCharacters = 400000;

  String get _key {
    final person = ref.read(currentUserProvider)?.id ?? '';
    return 'helper.talks.$person@${ref.read(serverUrlProvider)}';
  }

  @override
  List<HelperTalk> build() {
    ref
      ..watch(currentUserProvider.select((u) => u?.id))
      ..watch(serverUrlProvider);
    final saved = ref.watch(keyValueStoreProvider).getString(_key);
    if (saved == null) return const [];
    try {
      return [
        for (final t in jsonDecode(saved) as List<Object?>)
          HelperTalk.fromJson(asJsonMap(t)),
      ];
    } on Object {
      // Written by another version or by hand.
      return const [];
    }
  }

  /// Keeps [talk] as it is now, in place of what was kept of it.
  void keep(HelperTalk talk) {
    final lines = talk.lines;
    _put([
      HelperTalk(
        id: talk.id,
        at: talk.at,
        data: talk.data,
        lines: lines.length <= mostLines
            ? lines
            : lines.sublist(lines.length - mostLines),
      ),
      for (final t in state)
        if (t.id != talk.id) t,
    ]);
  }

  void remove(String id) => _put([
    for (final t in state)
      if (t.id != id) t,
  ]);

  void removeAll() => _put(const []);

  /// Puts back what was removed.
  void restore(List<HelperTalk> talks) {
    final back = {for (final t in talks) t.id};
    _put(
      [
        ...talks,
        for (final t in state)
          if (!back.contains(t.id)) t,
      ]..sort((a, b) => b.at.compareTo(a.at)),
    );
  }

  /// The oldest go first when there is no room.
  void _put(List<HelperTalk> talks) {
    final kept = <HelperTalk>[];
    final written = StringBuffer('[');
    for (final t in talks.take(mostTalks)) {
      final text = jsonEncode(t);
      if (written.length + text.length > mostCharacters) break;
      if (kept.isNotEmpty) written.write(',');
      written.write(text);
      kept.add(t);
    }
    written.write(']');
    state = List.unmodifiable(kept);
    final store = ref.read(keyValueStoreProvider);
    unawaited(
      (kept.isEmpty
              ? store.remove(_key)
              : store.setString(_key, written.toString()))
          // The store of the browser is full or closed: the conversations are
          // here until the window is.
          .catchError((Object _) {}),
    );
  }
}
