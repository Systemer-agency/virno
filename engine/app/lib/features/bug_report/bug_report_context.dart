/// What a bug report tells about the client:
/// collected once, when the user opens «Повідомити про проблему», so the
/// report shows the moment of the problem and not the dialog itself.
library;

import 'package:flutter/foundation.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../core/diagnostics/client_diagnostics.dart';
import '../../core/json.dart';
import '../../core/models/server_enums.g.dart';
import '../../core/providers.dart';
import '../../core/session.dart';
import '../../shell/router.dart';
import '../auth/auth_controller.dart';
import '../bases/bases_api.dart';
import 'personal_data.dart';
import 'user_agent.dart';

/// The kind of a report part, for the dialog's switches: always sent (the
/// program, the system, the window, the screen), the technical journal («Додати
/// технічний журнал»: the calls without their parameters, errors, timings,
/// module parts) or database data («Додати дані з бази»: the database,
/// organization, period, user, call parameters, open document).
enum BugReportPart { always, journal, data }

/// The keys of `context` that hold database data.
const _dataKeys = {'base', 'organization', 'period', 'user', 'page'};

/// The keys sent with every report.
const _alwaysKeys = {
  'app',
  'platform',
  'userAgent',
  'window',
  'route',
  'collectedAt',
};

/// The client part of a report: [json] is everything collected; [summary] is
/// what «Що буде надіслано» lists, each line belonging to its [parts] entry.
class BugReportContext {
  const BugReportContext({
    required this.json,
    required this.summary,
    this.parts = const [],
  });

  final JsonMap json;
  final List<(String, String)> summary;

  /// The part of each line of [summary] (a line without one belongs to the
  /// journal).
  final List<BugReportPart> parts;

  BugReportPart partOf(int line) =>
      line < parts.length ? parts[line] : BugReportPart.journal;

  static bool _allowed(BugReportPart part, bool journal, bool data) =>
      switch (part) {
        BugReportPart.always => true,
        BugReportPart.journal => journal,
        BugReportPart.data => data,
      };

  /// The lines of [summary] that are sent with these switches.
  List<(String, String)> summaryFor({
    required bool journal,
    required bool data,
  }) => [
    for (var i = 0; i < summary.length; i++)
      if (_allowed(partOf(i), journal, data)) summary[i],
  ];

  /// `context` as sent with these switches: without the journal, no calls,
  /// errors or module parts; without the data, no database, organization,
  /// period, user or open document, and the calls go without their parameters.
  JsonMap forSending({required bool journal, required bool data}) {
    final out = <String, Object?>{};
    for (final MapEntry(:key, :value) in json.entries) {
      final part = _alwaysKeys.contains(key)
          ? BugReportPart.always
          : _dataKeys.contains(key)
          ? BugReportPart.data
          : BugReportPart.journal;
      if (!_allowed(part, journal, data)) continue;
      out[key] = data ? value : _withoutParams(key, value);
    }
    return out;
  }

  /// The calls of `rpcCalls` (and of `previousPage`) without `params`.
  static Object? _withoutParams(String key, Object? value) {
    List<Object?> calls(Object? list) => [
      for (final c in list is List ? list : const [])
        if (c is Map) {...c.cast<String, Object?>()}..remove('params') else c,
    ];
    return switch (key) {
      'rpcCalls' => calls(value),
      'previousPage' when value is Map => {
        ...value.cast<String, Object?>(),
        if (value['rpcCalls'] != null) 'rpcCalls': calls(value['rpcCalls']),
      },
      _ => value,
    };
  }
}

/// A report part added by a module ([bugReportSections]): [json] goes to the
/// server under [key] of `context`; [summary] holds its lines of «Що буде
/// надіслано». Nothing a user wrote and no call parameter goes into one: the
/// module is responsible for what it sends.
class BugReportSection {
  const BugReportSection({
    required this.key,
    required this.json,
    required this.summary,
  });

  final String key;
  final JsonMap json;
  final List<(String, String)> summary;
}

/// What a module returns when the report opens: its part, or `null` if it has
/// nothing to add now (its panel was never opened). Asked once, within
/// [bugReportSectionWait].
typedef BugReportSectionSource = Future<BugReportSection?> Function(
  WidgetRef ref,
);

/// How long the report waits for a module's part: a late or failed part is left
/// out, and the report opens anyway. Modules are asked while the screenshot is
/// taken, so one that answers immediately adds no wait.
const bugReportSectionWait = Duration(seconds: 2);

/// Asks every module in [sources] for its part, each within [wait]; a late or
/// failed part is `null`.
Future<List<BugReportSection?>> askSections(
  WidgetRef ref,
  Iterable<BugReportSectionSource> sources, {
  Duration wait = bugReportSectionWait,
}) {
  Future<BugReportSection?> one(BugReportSectionSource source) async {
    try {
      return await source(ref).timeout(wait);
    } on Object {
      // A part that is late, fails or throws immediately is left out of the
      // report.
      return null;
    }
  }

  return Future.wait([for (final source in sources) one(source)]);
}

/// [collected] with [parts] added in their order; a part under a key the client
/// already has is left out. Like everything else the report sends, a part goes
/// through [maskPersonalData]: the module is responsible for sending no text,
/// the report for masking what slips through (an e-mail in a journal line).
BugReportContext withSections(
  BugReportContext collected,
  List<BugReportSection?> parts,
) {
  final json = {...collected.json};
  final summary = [...collected.summary];
  final kinds = [
    for (var i = 0; i < collected.summary.length; i++) collected.partOf(i),
  ];
  for (final part in parts) {
    if (part == null || json.containsKey(part.key)) continue;
    json[part.key] = maskPersonalData(part.json);
    summary.addAll(part.summary);
    kinds.addAll([for (final _ in part.summary) BugReportPart.journal]);
  }
  return BugReportContext(json: json, summary: summary, parts: kinds);
}

/// Collects the client's current context.
BugReportContext collectBugReportContext(BuildContext context, WidgetRef ref) {
  final diagnostics = ref.read(clientDiagnosticsProvider);
  final size = MediaQuery.sizeOf(context);
  final ratio = MediaQuery.devicePixelRatioOf(context);
  // Uses only providers that already exist, because collecting a report must
  // not start its own requests (the login screen has no session).
  final info = ref.read(systemInfoProvider.exists)
      ? ref.read(systemInfoProvider).value
      : null;
  final org = ref.read(activeOrganizationProvider.exists)
      ? ref.read(activeOrganizationProvider).value
      : null;
  final user = ref.read(currentUserProvider);
  final baseName = ref.read(currentBaseNameProvider);
  final session = ref.read(authProvider).session;
  final period = ref.read(workingPeriodProvider);
  String route;
  try {
    route = ref
        .read(routerProvider)
        .routerDelegate
        .currentConfiguration
        .uri
        .toString();
  } on Object {
    route = '';
  }
  final calls = diagnostics.rpcCalls.toList();
  final errors = diagnostics.errors.toList();
  // What still waits for the server, how the page loaded and what the page
  // before a reload left.
  final now = DateTime.now();
  final pending = diagnostics.pendingCalls();
  final previous = diagnostics.previousPage;
  final load = diagnostics.loadTiming;
  final page = diagnostics.currentPage();
  final platform = kIsWeb ? 'web' : defaultTargetPlatform.name;
  final agent = clientUserAgent();
  final baseId = session?.base.id ?? info?.baseId;

  final json = <String, Object?>{
    'app': {
      'version': ?info?.version,
      'build': clientBuild.isEmpty ? 'dev' : clientBuild,
    },
    'platform': platform,
    'userAgent': agent,
    'window': {
      'width': size.width.round(),
      'height': size.height.round(),
      // The browser reports 1.0000000318…: two decimals are enough.
      'devicePixelRatio': double.parse(ratio.toStringAsFixed(2)),
    },
    'route': route,
    if (baseId != null || baseName != null)
      'base': {'id': ?baseId, 'name': ?baseName},
    // A ФОП is an individual, so its name is personal data
    // ([maskPersonalData]).
    if (org != null)
      'organization': maskPersonalData({
        'id': org.id,
        'name': org.name,
        'kind': org.data['kind'],
      }),
    if (org != null) 'period': period.toString(),
    if (user != null) 'user': {'id': user.id, 'name': user.name},
    // The calls, the errors and the open object without personal data:
    // IBAN, РНОКПП, names of people, phones, e-mails.
    'rpcCalls': [for (final c in calls) maskPersonalData(c.toJson())],
    'pendingCalls': [for (final c in pending) c.toJson(now)],
    'loadTiming': ?load,
    if (previous != null) 'previousPage': maskPersonalData(previous),
    'errors': [for (final e in errors) maskPersonalData(e.toJson())],
    if (page != null) 'page': maskPersonalData(page.toJson()),
    'collectedAt': DateTime.now().toUtc().toIso8601String(),
  };

  final failed = calls.where((c) => c.isError).length;
  const always = BugReportPart.always;
  const journal = BugReportPart.journal;
  const data = BugReportPart.data;
  final lines = <(BugReportPart, String, String)>[
    (
      always,
      'Програма',
      [
        if (info?.version case final v? when v.isNotEmpty) 'версія $v',
        'збірка клієнта ${clientBuild.isEmpty ? 'dev' : clientBuild}',
      ].join(', '),
    ),
    (always, 'Платформа', kIsWeb ? 'браузер: $agent' : agent),
    (always, 'Вікно', '${size.width.round()} × ${size.height.round()}'),
    if (route.isNotEmpty) (always, 'Сторінка', route),
    if (baseName != null) (data, 'База', baseName),
    if (org != null)
      (
        data,
        'Організація',
        OrgKind.parse(org.data['kind']) == OrgKind.fop
            ? maskName(org.name)
            : org.name,
      ),
    if (org != null) (data, 'Робочий період', period.label),
    if (user != null) (data, 'Користувач', user.name),
    (
      journal,
      'Останні виклики сервера',
      failed == 0 ? '${calls.length}' : '${calls.length}, з помилкою: $failed',
    ),
    if (pending.isNotEmpty)
      (
        journal,
        'Виклики сервера, що ще виконуються',
        [for (final c in pending) '${c.method} — ${_seconds(c.runningAt(now))}']
            .join('; '),
      ),
    if (previous != null)
      (journal, 'До перезавантаження сторінки', _previousSummary(previous)),
    if (load?['firstFrameMs'] case final num ms)
      (
        journal,
        'Завантаження сторінки',
        _seconds(Duration(milliseconds: ms.round())),
      ),
    (journal, 'Помилки в програмі', '${errors.length}'),
    if (page != null)
      (
        data,
        'Відкрите на сторінці',
        [_pageKind(page.kind), ?page.title].join(': '),
      ),
    (data, 'Параметри викликів', 'що вводили в останніх викликах сервера'),
    (
      always,
      'Персональні дані',
      'IBAN, РНОКПП, імена людей, телефони й пошта в журналі викликів і в '
          'даних сторінки замасковано',
    ),
    (
      always,
      'Сервер додасть',
      'версію, збірку, ОС і формат даних; з даними бази — назву бази, '
          'користувача й запити, що виконуються',
    ),
  ];
  return BugReportContext(
    json: json,
    summary: [for (final (_, label, value) in lines) (label, value)],
    parts: [for (final (part, _, _) in lines) part],
  );
}

String _pageKind(String kind) => switch (kind) {
  'document' => 'документ (усі поля й рядки)',
  'catalogItem' => 'елемент довідника (усі поля)',
  'report' => 'параметри звіту',
  _ => kind,
};

/// A duration as the summary of a report reads it: «12,3 с».
String _seconds(Duration d) {
  final tenths = (d.inMilliseconds / 100).round();
  return '${tenths ~/ 10},${tenths % 10} с';
}

/// What the page before a reload left: its calls and those still running.
String _previousSummary(JsonMap previous) {
  final calls = previous['rpcCalls'];
  final pending = previous['pendingCalls'];
  final n = calls is List ? calls.length : 0;
  final running = pending is List ? pending.length : 0;
  return running == 0
      ? 'викликів сервера: $n'
      : 'викликів сервера: $n, не дочекалися відповіді: $running';
}
