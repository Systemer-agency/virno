import 'dart:convert';

import '../../core/json.dart';
import '../../core/models/server_enums.g.dart';
import '../../core/rpc/rpc_client.dart';
import 'helper_api.dart';

/// What the helper asked to read, done by the client.
///
/// The help is read as the signed-in person. Everything else ([_read]) goes
/// with a token of the person that only reads (`session.agentToken.create
/// {access: "READ"}`): the server refuses every write, whatever the model
/// asks for, and shows only what the person may see. The token lives for ten
/// minutes and only in memory.
///
/// A refusal is an answer too: the model reads why and corrects itself or tells
/// the person.
final class HelperTools {
  HelperTools(this._transport, {DateTime Function()? now})
    : _now = now ?? DateTime.now;

  final HelperTransport _transport;
  final DateTime Function() _now;

  /// The most characters of one result: a longer one is cut, and the model asks
  /// for less.
  static const longestResult = 20000;

  static const _ttl = Duration(minutes: 10);

  /// A token with less time left is not used: a report may take a while.
  static const _spare = Duration(minutes: 1);

  /// The methods that tell of the program and not of the base.
  static const _ofProgram = 'api.';

  /// The answer to the tools that read the base without the consent.
  static const notAllowed =
      'Людина не дозволила читати дані бази. Дозвіл вмикає перемикач «Читати '
      'дані бази» внизу панелі помічника. Поясніть, де знайти відповідь у '
      'програмі.';

  String? _token;
  DateTime? _until;

  /// What the person sees while [call] runs.
  static String stepOf(HelperCall call) {
    final a = call.arguments ?? const {};
    String? text(String key) => switch (a[key]) {
      final String s when s.trim().isNotEmpty => s.trim(),
      _ => null,
    };
    return switch (call.tool) {
      'help_search' => switch (text('query')) {
        final q? => 'Шукаю в довідці: $q',
        null => 'Шукаю в довідці',
      },
      'help_page' => 'Читаю довідку',
      'draft' => 'Заповнюю форму документа',
      _ => switch (text('step')) {
        final s? => 'Дивлюся: $s',
        null => 'Дивлюся в програмі',
      },
    };
  }

  /// What [call] read, for the list over the answer; `null` if it read nothing.
  static String? sourceOf(HelperCall call) => switch (call.tool) {
    'help_search' || 'help_page' => 'довідка',
    'draft' => null,
    _ => switch (call.arguments) {
      {'method': final String m} when m.startsWith(_ofProgram) =>
        'опис програми',
      {'step': final String step} when step.trim().isNotEmpty => step.trim(),
      _ => 'дані програми',
    },
  };

  /// The API with the token that only reads.
  late final Rpc reader = _TokenRpc(this);

  /// The result of [call] as the model gets it. [data]: the person allowed to
  /// read the base. [draft] fills in a document from the arguments of the tool
  /// `draft` and returns what came out.
  Future<String> run(
    HelperCall call, {
    required bool data,
    required Future<Object?> Function(JsonMap arguments) draft,
  }) async {
    final arguments = call.arguments;
    if (arguments == null) {
      return 'Аргументи виклику — не JSON-об\'єкт. Повторіть виклик.';
    }
    try {
      return _cut(
        jsonEncode(switch (call.tool) {
          'help_search' => await _transport.person.call('help.search', {
            'query': '${arguments['query'] ?? ''}',
            'limit': 6,
          }),
          'help_page' => await _transport.person.call('help.page.get', {
            'id': '${arguments['id'] ?? ''}',
            'anchor': ?arguments['anchor'],
            'from': ?arguments['from'],
          }),
          'read' => await _read(arguments, data: data),
          'draft' => data ? await draft(arguments) : notAllowed,
          final other => 'Інструмента «$other» немає.',
        }),
      );
    } on RpcException catch (e) {
      return _cut(
        jsonEncode({
          'error': {'code': e.code, 'message': e.message, 'data': ?e.data},
        }),
      );
    }
  }

  Future<Object?> _read(JsonMap arguments, {required bool data}) async {
    final method = arguments['method'];
    if (method is! String || method.trim().isEmpty) {
      return 'Не вказано method.';
    }
    if (!data && !method.startsWith(_ofProgram)) return notAllowed;
    final params = switch (arguments['params']) {
      final Map<Object?, Object?> p => asJsonMap(p),
      _ => const <String, Object?>{},
    };
    return _call(method, params);
  }

  Future<Object?> _call(String method, JsonMap? params) async {
    final reader = _transport.reader(() => _token);
    if (_token == null || _expired) await _issue();
    try {
      return await reader.call(method, params);
    } on RpcException catch (e) {
      if (!e.isSessionLost) rethrow;
      // The server forgot the token (a restart): once more with a new one.
      await _issue();
      return reader.call(method, params);
    }
  }

  bool get _expired {
    final until = _until;
    return until == null || !_now().add(_spare).isBefore(until);
  }

  Future<void> _issue() async {
    _token = null;
    final asked = _now();
    final answer = asJsonMap(
      await _transport.person.call('session.agentToken.create', {
        'access': TokenAccess.read.wire,
        'label': 'helper',
        'ttlSeconds': _ttl.inSeconds,
      }),
    );
    _token = JsonReader(answer).requireString('token');
    _until = asked.add(_ttl);
  }

  static String _cut(String text) {
    if (text.length <= longestResult) return text;
    // Not in the middle of a character of two units.
    final half = text.codeUnitAt(longestResult - 1) & 0xFC00 == 0xD800;
    final end = half ? longestResult - 1 : longestResult;
    return '${text.substring(0, end)}… (обрізано: показано $end із '
        '${text.length} знаків; звузьте запит)';
  }
}

/// The API as [HelperTools] calls it: with its token, whenever that is issued.
final class _TokenRpc implements Rpc {
  const _TokenRpc(this._tools);

  final HelperTools _tools;

  @override
  Future<Object?> call(String method, [JsonMap? params]) =>
      _tools._call(method, params);

  @override
  Future<List<RpcOutcome>> batch(List<RpcRequest> requests) =>
      throw UnsupportedError('the helper sends no batches');
}
