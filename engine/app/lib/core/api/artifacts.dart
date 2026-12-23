/// Conditional reads of server artifacts. An artifact method (`meta.model`,
/// `meta.accounts`, `api.*`, `report.keyBalance.list` …) called with
/// `ifNoneMatch` returns `{etag, value}`, or `{notModified: true, etag}` if
/// `ifNoneMatch` is the current `etag`. The client then keeps what it has, and
/// the server neither builds nor sends it again.
library;

import 'dart:convert';

import '../json.dart';
import '../rpc/rpc_client.dart';

/// `ifNoneMatch` of a first read: no `etag` matches it, the server answers
/// with the value and its `etag`.
const noEtag = '-';

/// An answer of a conditional read.
final class ArtifactAnswer {
  const ArtifactAnswer({
    required this.etag,
    this.value,
    this.notModified = false,
  });

  /// Parses the server's [json] response to [method]. A server that does not
  /// know the protocol returns the bare value, which is treated as a value
  /// without an `etag` (`''`), so the next read asks for it again.
  factory ArtifactAnswer.fromJson(Object? json, String method) {
    if (json is Map && json['etag'] is String) {
      final m = asJsonMap(json, method);
      final etag = m['etag'] as String;
      if (m['notModified'] == true) {
        return ArtifactAnswer(etag: etag, notModified: true);
      }
      if (m.containsKey('value')) {
        return ArtifactAnswer(etag: etag, value: m['value']);
      }
    }
    return ArtifactAnswer(etag: '', value: json);
  }

  final String etag;

  /// The value; `null` when [notModified].
  final Object? value;

  /// The kept value of [etag] is the current one.
  final bool notModified;
}

/// Calls the artifact [method] with [params], passing [etag] (that of the kept
/// value) as `ifNoneMatch`; `null` means nothing is kept, and [noEtag] is sent.
Future<ArtifactAnswer> readArtifact(
  Rpc rpc,
  String method, {
  JsonMap params = const {},
  String? etag,
}) async => ArtifactAnswer.fromJson(
  await rpc.call(method, {
    ...params,
    'ifNoneMatch': etag == null || etag.isEmpty ? noEtag : etag,
  }),
  method,
);

/// Artifacts read in this window, kept in memory with their `etag`s. The next
/// read of the same method and params sends `ifNoneMatch`, and on `notModified`
/// it returns the previously parsed value: the same object, so its watchers are
/// not rebuilt.
class SessionArtifacts {
  final _kept = <String, (String, Object?)>{};

  static String _key(String method, JsonMap params) =>
      '$method ${jsonEncode(params)}';

  /// Reads the value of [method] with [params] and runs [parse] on it; returns
  /// the kept value if the server says it is current.
  Future<T> read<T>(
    Rpc rpc,
    String method,
    T Function(Object? json) parse, {
    JsonMap params = const {},
  }) async {
    final key = _key(method, params);
    final kept = _kept[key];
    final answer = await readArtifact(
      rpc,
      method,
      params: params,
      etag: kept?.$1,
    );
    if (answer.notModified) {
      final again = _kept[key];
      if (again != null && again.$1 == answer.etag && again.$2 is T) {
        return again.$2 as T;
      }
      // Forgotten meanwhile: ask for the value.
      _kept.remove(key);
      return read(rpc, method, parse, params: params);
    }
    final value = parse(answer.value);
    if (answer.etag.isNotEmpty) _kept[key] = (answer.etag, value);
    return value;
  }

  /// The `etag` kept for [method] with [params].
  String? etagOf(String method, [JsonMap params = const {}]) =>
      _kept[_key(method, params)]?.$1;

  /// Forgets everything.
  void clear() => _kept.clear();
}
