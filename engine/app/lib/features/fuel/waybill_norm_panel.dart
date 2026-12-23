import 'dart:async';
import 'dart:convert';
import 'dart:math' as math;

import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../core/format/formatters.dart';
import '../../core/json.dart';
import '../../core/models/models.dart';
import '../../core/providers.dart';
import '../../core/ui/actions/app_commands.dart';
import '../../core/ui/app_dialog/app_dialog.dart';
import '../../core/ui/ds/ds.dart';
import '../../core/ui/split_pane/split_pane.dart';
import '../../core/ui_prefs.dart';
import '../../core/ui/error_view/error_view.dart';

/// Document type of a waybill (mod-fuel).
const waybillDocType = 'fuel.waybill';

/// Delay of the recalculation after the last change of the route.
const normCalcDebounce = Duration(milliseconds: 400);

/// A row of `fuel.norm.calculate`: a segment, the equipment or the heater.
@immutable
class NormCalcRow {
  const NormCalcRow({
    required this.part,
    required this.formula,
    required this.qty,
    this.kind,
    this.km,
    this.percent,
  });

  factory NormCalcRow.fromJson(JsonReader r) => NormCalcRow(
    part: WaybillNormPart.parse(r.optString('part')) ?? WaybillNormPart.route,
    kind: WaybillRouteKind.parse(r.optString('kind')),
    km: r.optString('km'),
    percent: r.optString('percent'),
    formula: r.stringOr('formula', ''),
    qty: r.stringOr('qty', '0'),
  );

  final WaybillNormPart part;

  /// The segment kind of a [WaybillNormPart.route] row.
  final WaybillRouteKind? kind;
  final String? km;
  final String? percent;
  final String formula;
  final String qty;

  /// «Місто», «За містом», «Спецобладнання» …
  String get label => switch (part) {
    WaybillNormPart.equipment || WaybillNormPart.heater => part.label,
    // Uses short segment names in the panel's narrow table.
    WaybillNormPart.route => switch (kind) {
      WaybillRouteKind.city => 'Місто',
      WaybillRouteKind.outside => 'За містом',
      WaybillRouteKind.offroad => 'Бездоріжжя',
      null => 'Ділянка',
    },
  };
}

/// The answer of `fuel.norm.calculate`.
@immutable
class NormCalc {
  const NormCalc({
    required this.rows,
    required this.normQty,
    this.baseNorm,
    this.warnings = const [],
  });

  factory NormCalc.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return NormCalc(
      baseNorm: r.optString('baseNorm'),
      normQty: r.stringOr('normQty', '0'),
      rows: [
        for (final row in r.mapList('rows'))
          NormCalcRow.fromJson(JsonReader(row)),
      ],
      warnings: r.notices('warnings'),
    );
  }

  final String? baseNorm;
  final List<NormCalcRow> rows;
  final String normQty;
  final List<ServerNotice> warnings;
}

/// Parameters of `fuel.norm.calculate` for a waybill form, or `null` while the
/// vehicle is not chosen.
JsonMap? normCalcParams(Document doc) {
  final vehicle = doc.header['vehicle'];
  if (vehicle is! String || vehicle.isEmpty) return null;
  final routes = <JsonMap>[
    for (final r in doc.tables['routes'] ?? const <DocRow>[])
      if (r['kind'] is String && Fmt.isDecimal(r['km']))
        {
          'kind': r['kind'],
          'km': '${r['km']}',
          if (Fmt.isDecimal(r['tkm'])) 'tkm': '${r['tkm']}',
          if (r['extraCode'] is String && (r['extraCode'] as String).isNotEmpty)
            'extraCode': r['extraCode'],
        },
  ];
  String? number(String field) {
    final v = doc.header[field];
    return Fmt.isDecimal(v) ? '$v' : null;
  }

  return {
    'org': doc.org,
    'vehicle': vehicle,
    'date': doc.date,
    'routes': routes,
    'equipmentHours': ?number('equipmentHours'),
    'heaterHours': ?number('heaterHours'),
    'heaterPercent': ?number('heaterPercent'),
  };
}

/// A waybill's norm, actual, overrun and saving as the server gives them
/// (decimal strings). The norm comes from the live calculation of the route
/// ([normCalcProvider], which also covers a draft not saved yet); the actual,
/// the overrun and the saving come from the header the server computed
/// (`actualQty`, `overNormQty`, `economyQty` of the last recalculation). The
/// client compares nothing itself.
@immutable
class NormSummary {
  const NormSummary({
    required this.norm,
    this.actual,
    this.over = '0',
    this.economy = '0',
  });

  /// [normQty] of the live calculation and the computed fields of [doc].
  factory NormSummary.of(Document doc, String normQty) {
    String? field(String name) => switch (doc.header[name]) {
      final v? when Fmt.isDecimal(v) => '$v',
      _ => null,
    };
    return NormSummary(
      norm: normQty,
      actual: field('actualQty'),
      over: field('overNormQty') ?? '0',
      economy: field('economyQty') ?? '0',
    );
  }

  final String norm;

  /// `null` if the actual is not known yet.
  final String? actual;
  final String over;
  final String economy;

  bool get isOver => Fmt.signOf(over) > 0;
  bool get isEconomy => Fmt.signOf(economy) > 0;
}

/// `fuel.norm.calculate` for the parameters [key], the JSON of [normCalcParams]
/// (a string, so that equal parameters share one request).
final normCalcProvider = FutureProvider.autoDispose.family<NormCalc, String>((
  ref,
  key,
) async {
  final json = await ref
      .watch(rpcProvider)
      .call('fuel.norm.calculate', asJsonMap(jsonDecode(key)));
  return NormCalc.fromJson(asJsonMap(json));
});

/// The key of [normCalcProvider] for [doc], `null` while the vehicle is not
/// chosen.
String? normCalcKey(Document doc) => switch (normCalcParams(doc)) {
  final params? => jsonEncode(params),
  null => null,
};

/// Alt+N («Норма»): collapses or expands the panel; matched by the place of
/// the key too, since the Ukrainian layout types «т» there.
const waybillNormToggleKey = SingleActivator(
  LogicalKeyboardKey.keyN,
  alt: true,
);

/// Minimum width of the panel beside the fields.
const waybillPanelMinWidth = 320.0;

/// Share of the form the panel takes when nothing is stored.
const waybillPanelShare = 0.24;

/// Width of the fields laid out in two grid columns: a form that cannot fit
/// them beside the panel shows the panel collapsed.
const waybillFieldsMinWidth = 2 * DsForm.columnMinWidth + DsForm.columnGap;

/// `ui.prefs` id of the panel ([SplitPrefs]: its share and whether the
/// user collapsed it).
const waybillPanelId = 'waybill.normPanel';

/// A waybill form's fields with the «Розрахунок норми» panel to the right:
///
/// - the norm is recalculated [normCalcDebounce] after the last change of the
///   route ([normCalcProvider]); the previous result stays on screen meanwhile;
/// - the panel collapses into a narrow strip (with its button, a double click
///   on the divider or [waybillNormToggleKey]); the choice is stored
///   ([waybillPanelId]) and the divider keeps the share the user dragged it to;
/// - without a vehicle there is nothing to show, so the panel is just the
///   strip;
/// - a form too narrow for the fields in two columns ([waybillFieldsMinWidth])
///   beside the panel shows it collapsed; the key or the button opens it for
///   the session, on a phone ([DsBreakpoint.phone]) in place of the fields.
class WaybillWithNorm extends ConsumerStatefulWidget {
  const WaybillWithNorm({super.key, required this.doc, required this.fields});

  final Document doc;
  final Widget fields;

  @override
  ConsumerState<WaybillWithNorm> createState() => _WaybillWithNormState();
}

class _WaybillWithNormState extends ConsumerState<WaybillWithNorm> {
  /// Keeps the state of the fields when the panel opens or closes.
  final _fieldsKey = GlobalKey(debugLabel: 'waybill fields');
  Timer? _timer;

  /// The parameters last requested and those being calculated.
  String? _asked;
  String? _key;

  /// The last answer, shown while the next one is calculated.
  NormCalc? _last;

  /// Opened or closed with the key on a form too narrow for the panel
  /// (not stored).
  bool _openWhenNarrow = false;

  /// Whether the panel fits beside the fields and whether it is open
  /// (last layout).
  bool _fits = true;
  bool _open = false;

  @override
  void initState() {
    super.initState();
    _asked = _key = normCalcKey(widget.doc);
    HardwareKeyboard.instance.addHandler(_onKey);
  }

  @override
  void didUpdateWidget(covariant WaybillWithNorm oldWidget) {
    super.didUpdateWidget(oldWidget);
    final key = normCalcKey(widget.doc);
    if (key == _asked) return;
    _asked = key;
    _timer?.cancel();
    if (key == null) {
      _key = null;
      return;
    }
    _timer = Timer(normCalcDebounce, () {
      if (mounted) setState(() => _key = key);
    });
  }

  @override
  void dispose() {
    HardwareKeyboard.instance.removeHandler(_onKey);
    _timer?.cancel();
    super.dispose();
  }

  String get _prefKey => UiPrefKeys.split(waybillPanelId);

  void _setOpen(bool open) {
    if (!_fits) {
      setState(() => _openWhenNarrow = open);
      return;
    }
    final stored = SplitPrefs.read(ref, waybillPanelId);
    ref
        .read(layoutPrefsProvider.notifier)
        .set(
          _prefKey,
          SplitPrefs(
            fraction: stored?.fraction ?? waybillPanelShare,
            collapsed: !open,
          ).toJson(),
        );
  }

  /// Handles [waybillNormToggleKey] wherever the focus is in the form,
  /// including on the form's own scope, which is above this widget, so the key
  /// is caught before the focus tree; not while a dialog is over it.
  bool _onKey(KeyEvent event) {
    final keyboard = HardwareKeyboard.instance;
    if (event is! KeyDownEvent ||
        !keyboard.isAltPressed ||
        keyboard.isControlPressed ||
        keyboard.isShiftPressed ||
        keyboard.isMetaPressed) {
      return false;
    }
    if (event.physicalKey != PhysicalKeyboardKey.keyN &&
        event.logicalKey != waybillNormToggleKey.trigger) {
      return false;
    }
    if (!mounted || _key == null || DialogHost.openCount.value > 0) {
      return false;
    }
    if (!(ModalRoute.of(context)?.isCurrent ?? true)) return false;
    _setOpen(!_open);
    return true;
  }

  @override
  Widget build(BuildContext context) {
    final key = _key;
    final value = key == null ? null : ref.watch(normCalcProvider(key));
    if (value?.value case final v?) _last = v;
    if (key == null) _last = null;
    final calc = NormCalcView(
      doc: widget.doc,
      result: value?.value ?? _last,
      busy: value?.isLoading ?? false,
      error: value != null && value.hasError && !value.isLoading
          ? value.error
          : null,
    );
    // Rebuilds when the choice changes or arrives from the database; until then
    // it is read through the browser cache.
    ref.watch(layoutPrefsProvider.select((m) => m[_prefKey]));
    final collapsed = SplitPrefs.read(ref, waybillPanelId)?.collapsed;
    final fields = KeyedSubtree(key: _fieldsKey, child: widget.fields);
    return LayoutBuilder(
      builder: (context, box) {
        final width = box.maxWidth;
        _fits =
            width >=
            waybillFieldsMinWidth +
                waybillPanelMinWidth +
                SplitPane.dividerSize;
        final open = _open =
            key != null && (_fits ? collapsed != true : _openWhenNarrow);
        // A phone has no room beside the fields, so the open panel takes their
        // place (they keep their state) until it is collapsed.
        if (open && DsBreakpoint.isPhone(width)) {
          return Stack(
            fit: StackFit.expand,
            children: [
              Offstage(child: fields),
              WaybillNormPanel(calc: calc, onCollapse: () => _setOpen(false)),
            ],
          );
        }
        return open
            ? SplitPane(
                id: waybillPanelId,
                axis: Axis.horizontal,
                initialSecond: waybillPanelShare,
                minFirst: _fits
                    ? waybillFieldsMinWidth
                    : math.max(
                        0,
                        math.min(
                          DsForm.columnMinWidth,
                          width - waybillPanelMinWidth - SplitPane.dividerSize,
                        ),
                      ),
                minSecond: waybillPanelMinWidth,
                collapsed: false,
                onCollapsedChanged: (c) => _setOpen(!c),
                first: fields,
                second: WaybillNormPanel(
                  calc: calc,
                  onCollapse: () => _setOpen(false),
                ),
              )
            : Row(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  Expanded(child: fields),
                  _CollapsedNorm(
                    calc: calc,
                    onExpand: key == null ? null : () => _setOpen(true),
                  ),
                ],
              );
      },
    );
  }
}

/// What the norm panel shows: the document, the last answer, whether the
/// next one is being calculated, the error of the last request.
@immutable
class NormCalcView {
  const NormCalcView({
    required this.doc,
    required this.result,
    required this.busy,
    required this.error,
  });

  final Document doc;
  final NormCalc? result;
  final bool busy;
  final Object? error;

  bool get empty => normCalcParams(doc) == null;

  NormSummary? get summary => switch (result) {
    final r? when !empty => NormSummary.of(doc, r.normQty),
    _ => null,
  };
}

/// The waybill form's «Розрахунок норми»: each segment's formula by the norm
/// order in force on the date (`fuel.norm.calculate`) and the «Норма / Факт /
/// Перевитрата / Економія» totals; an overrun has the warning tone.
class WaybillNormPanel extends StatelessWidget {
  const WaybillNormPanel({
    super.key,
    required this.calc,
    required this.onCollapse,
  });

  final NormCalcView calc;
  final VoidCallback onCollapse;

  @override
  Widget build(BuildContext context) {
    final result = calc.result;
    final children = <Widget>[
      SectionTitle(
        'Розрахунок норми',
        icon: Icons.local_gas_station_outlined,
        trailing: [
          if (calc.busy) const DsSpinner(),
          ToolbarIconButton(
            key: const Key('waybill-norm-collapse'),
            icon: Icons.chevron_right,
            tooltip: AppCommands.withKey(
              context,
              'Згорнути розрахунок норми',
              waybillNormToggleKey,
            ),
            dense: true,
            inTabOrder: false,
            onPressed: onCollapse,
          ),
        ],
      ),
      const SizedBox(height: DsSpace.md),
    ];
    if (calc.empty) {
      children.add(Text(_emptyText, style: DsText.muted(context)));
    } else if (calc.error case final e?) {
      children.add(Text(describeError(e), style: DsText.muted(context)));
    } else if (result != null) {
      if (result.baseNorm case final b?) {
        final h = calc.doc.header;
        final place = [
          if (h[r'fuelItem$'] case final String f when f.isNotEmpty) f,
          if (h[r'tank$'] case final String t when t.isNotEmpty) t,
        ].join(' · ');
        children.add(
          Text(
            [
              'Базова норма Hs: ${Fmt.decimal(b)} л/100 км',
              if (place.isNotEmpty) place,
            ].join(' · '),
            style: DsText.caption(context),
          ),
        );
        children.add(const SizedBox(height: DsSpace.sm));
      }
      if (result.warnings.isNotEmpty) {
        children.add(
          ServerNotices(
            key: const Key('waybill-norm-warnings'),
            result.warnings,
            dense: true,
          ),
        );
      }
      if (result.rows.isNotEmpty) {
        children.add(
          SimpleTable(
            columns: const [
              SimpleColumn('Складова', width: IntrinsicColumnWidth()),
              SimpleColumn(
                'K, %',
                width: IntrinsicColumnWidth(),
                numeric: true,
              ),
              SimpleColumn('Розрахунок'),
              SimpleColumn(
                'Норма, л',
                width: IntrinsicColumnWidth(),
                numeric: true,
              ),
            ],
            rows: [
              for (final r in result.rows)
                [
                  SimpleCell(r.label),
                  SimpleCell(r.percent == null ? '' : Fmt.decimal(r.percent)),
                  SimpleCell(r.formula),
                  SimpleCell(Fmt.litres(r.qty)),
                ],
            ],
          ),
        );
      }
      children
        ..add(const SizedBox(height: DsSpace.lg))
        ..add(_Totals(summary: calc.summary!));
    }
    return Padding(
      padding: const EdgeInsets.all(DsSpace.lg),
      child: SingleChildScrollView(
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: children,
        ),
      ),
    );
  }
}

const _emptyText =
    'Оберіть транспортний засіб — норма рахується за наказом, чинним на дату листа';

/// The collapsed panel: a strip with the button that expands it and, when
/// the fact is above the norm, the warning of the overrun.
class _CollapsedNorm extends StatelessWidget {
  const _CollapsedNorm({required this.calc, required this.onExpand});

  final NormCalcView calc;

  /// `null` if there is nothing to show yet (no vehicle).
  final VoidCallback? onExpand;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final summary = calc.summary;
    final over = summary != null && summary.isOver;
    return DecoratedBox(
      decoration: BoxDecoration(
        border: BorderDirectional(
          start: BorderSide(color: scheme.outlineVariant),
        ),
      ),
      child: Padding(
        padding: const EdgeInsets.symmetric(vertical: DsSpace.sm),
        child: Column(
          children: [
            ToolbarIconButton(
              key: const Key('waybill-norm-expand'),
              icon: Icons.local_gas_station_outlined,
              tooltip: onExpand == null
                  ? _emptyText
                  : AppCommands.withKey(
                      context,
                      'Розрахунок норми — розгорнути',
                      waybillNormToggleKey,
                    ),
              dense: true,
              inTabOrder: false,
              onPressed: onExpand,
            ),
            if (calc.busy) const DsSpinner(),
            if (over)
              Tooltip(
                key: const Key('waybill-norm-over-mark'),
                message: 'Перевитрата ${Fmt.litres(summary.over)} л',
                child: Icon(
                  Icons.warning_amber_rounded,
                  size: DsSize.fieldIcon,
                  color: scheme.toneColor(StatusTone.warning),
                ),
              ),
          ],
        ),
      ),
    );
  }
}

class _Totals extends StatelessWidget {
  const _Totals({required this.summary});

  final NormSummary summary;

  @override
  Widget build(BuildContext context) {
    String l(String litres) => '${Fmt.litres(litres)} л';
    final actual = summary.actual;
    return Wrap(
      spacing: DsSpace.xl,
      runSpacing: DsSpace.sm,
      children: [
        _Figure(label: 'Норма', value: l(summary.norm)),
        _Figure(label: 'Факт', value: actual == null ? '—' : l(actual)),
        if (summary.isOver)
          StatusBadge(
            key: const Key('waybill-over-norm'),
            tone: StatusTone.warning,
            icon: Icons.warning_amber_rounded,
            label: 'Перевитрата ${l(summary.over)}',
            emphasis: true,
          )
        else
          _Figure(label: 'Перевитрата', value: l('0')),
        if (summary.isEconomy)
          StatusBadge(
            key: const Key('waybill-economy'),
            tone: StatusTone.success,
            icon: Icons.check_circle_outline,
            label: 'Економія ${l(summary.economy)}',
          )
        else
          _Figure(label: 'Економія', value: l('0')),
      ],
    );
  }
}

class _Figure extends StatelessWidget {
  const _Figure({required this.label, required this.value});

  final String label;
  final String value;

  @override
  Widget build(BuildContext context) => Text.rich(
    TextSpan(
      children: [
        TextSpan(text: '$label: ', style: DsText.muted(context)),
        TextSpan(text: value, style: DsText.strong(context)),
      ],
    ),
  );
}
