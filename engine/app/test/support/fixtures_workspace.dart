// The workplace of a section on a fake server: `workspace` of `meta.sections`
// and `review.signal.list`.
//
// `meta/workspace_trade.json` is a recording from ledgerd (`demo_trade`): the
// summaries, the core actions and the core signal «Непроведені документи». Its
// `_synthetic` part (the actions and the signals of the modules in «Продаж» and
// «Банк і каса») is laid over it until the modules declare their own.
import 'dart:convert';
import 'dart:io';

import 'package:oblik/core/json.dart';

import 'fake_rpc.dart';
import 'support_dir.dart';

/// The code of the core signal «Непроведені документи».
const unpostedSignal = 'engine.unposted_documents';

/// `workspace` by the code of a section: the recording with the synthetic
/// actions and signals of the modules after those of the core.
Map<String, JsonMap> workspaceOf() {
  final file = asJsonMap(
    jsonDecode(
      File('$supportDir/meta/workspace_trade.json').readAsStringSync(),
    ),
  );
  final synthetic = asJsonMap(file['_synthetic']);
  List<Object?> list(JsonMap? m, String key) =>
      m == null ? const [] : asJsonList(m[key], key);
  return {
    for (final MapEntry(:key, :value) in file.entries)
      if (!key.startsWith('_'))
        key: () {
          final real = asJsonMap(value);
          final extra = synthetic[key] == null
              ? null
              : asJsonMap(synthetic[key]);
          return {
            ...real,
            'actions': [...list(real, 'actions'), ...list(extra, 'actions')],
            'signals': [...list(real, 'signals'), ...list(extra, 'signals')],
          };
        }(),
  };
}

/// `meta.sections` of [rpc] with the `workspace` from [workspaces] (by default
/// [workspaceOf]) on the visible sections it names, as the server returns it; a
/// hidden section has none.
void fakeWorkspace(FakeRpc rpc, {Map<String, JsonMap>? workspaces}) {
  final base = rpc.handlerOf('meta.sections')!;
  final ws = workspaces ?? workspaceOf();
  rpc.on('meta.sections', (p) async {
    final sections = asJsonList(await base(p), 'meta.sections');
    return [
      for (final s in sections.map(asJsonMap))
        {
          ...s,
          if (s['visible'] != false && ws[s['code']] != null)
            'workspace': ws[s['code']],
        },
    ];
  });
}

/// A counted signal of `review.signal.list` (`SignalView`).
JsonMap signalView(
  String code,
  int count, {
  String? label,
  String? task,
  String text = '',
  String severity = 'INFO',
  String? amount,
  String? date,
  int? overdue,
  JsonMap? target,
  String cost = 'LIGHT',
}) => {
  'code': code,
  'label': ?label,
  'task': ?task,
  'count': count,
  'amount': ?amount,
  'date': ?date,
  'overdue': ?overdue,
  'text': text,
  'severity': severity,
  'target': ?target,
  if (target != null)
    'link': '/#/open?t=${base64Url.encode(utf8.encode(jsonEncode(target)))}',
  'cost': cost,
  'checkedAt': '2026-03-20T10:42:00Z',
};

/// `review.signal.list` of [rpc] for a section, or for every section when none is
/// asked («Що зробити» of the desktop): the [values] by code and the [failed] ones
/// with their reasons, as the server answers: only the requested `signals`, and
/// only the light ones with `cost: LIGHT`.
void fakeSignals(
  FakeRpc rpc,
  Map<String, JsonMap> values, {
  Map<String, String> failed = const {},
}) {
  rpc.on('review.signal.list', (p) {
    final only = p['signals'] == null
        ? null
        : asJsonList(p['signals'], 'signals').cast<String>();
    final light = p['cost'] == 'LIGHT';
    bool asked(String code, String cost) =>
        (only == null || only.contains(code)) && (!light || cost == 'LIGHT');
    return {
      'org': p['org'],
      'section': ?p['section'],
      'period': p['period'],
      'today': '2026-03-20',
      'horizonDays': 7,
      'signals': [
        for (final v in values.values)
          if (asked(v['code']! as String, v['cost']! as String)) v,
      ],
      'failed': [
        for (final MapEntry(:key, :value) in failed.entries)
          if (only == null || only.contains(key))
            {'code': key, 'label': key, 'reason': value},
      ],
    };
  });
}
