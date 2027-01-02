import '../../../core/ui/ds/ds.dart';

import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/format/decimal.dart';
import '../../../core/format/formatters.dart';
import '../../../core/format/period.dart';
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/async_view/async_view.dart';
import '../../../core/ui/dense_table/dense_table.dart';
import '../../../shell/routes.dart';
import '../vat_api.dart';
import '../vat_filed_banner.dart';
import '../vat_models.dart';
import 'vat_return_settings_block.dart';
import '../../../core/ui/xml_viewer/xml_viewer.dart';
import '../../regforms/regforms_models.dart';
import 'vat_tab_body.dart';

/// «Перегляд рядків»: the lines of the declaration as the XML of ДПС.
const _rowsKey = SingleActivator(LogicalKeyboardKey.keyX, alt: true);

/// Main lines of the VAT return (J0200126) for the working period plus the
/// XML in demo format; a warning when the books changed after the return
/// was filed (with «Скласти уточнюючий розрахунок» / «Звітна нова»), and
/// the block «Від'ємне значення» (lines 20.1, 20.2) beside the lines.
class VatDeclarationView extends ConsumerWidget {
  const VatDeclarationView({
    super.key,
    required this.org,
    required this.period,
  });

  final String org;
  final Period period;

  VatPeriodKey get _key => (org: org, period: period.toString());

  /// `J0200126_2026-03.xml`.
  String get xmlFileName => 'J0200126_$period.xml';

  void _reload(WidgetRef ref) {
    ref
      ..invalidate(vatDeclarationProvider(_key))
      ..invalidate(vatCorrectionPlanProvider(_key));
  }

  /// «Звітна нова»: opens the return package in «Регламентована звітність» with
  /// the state «звітний новий» selected; Ctrl+S there exports it.
  void _newReturn(BuildContext context, VatDeclaration d) => context.go(
    AppRoutes.regformsPage(
      module: 'vat',
      form: d.dpsForm ?? 'J0200126',
      period: d.reportPeriod,
      state: RegformDocState.new_.wire,
    ),
  );

  /// «II квартал 2027 року · подати до 09.08.2027 · сплатити до 19.08.2027»:
  /// the period of the return and its deadlines, as the server returns them.
  static String _periodLine(VatDeclaration d) =>
      '${d.periodLabel} · подати до ${Fmt.date(d.filingDeadline)} · '
      'сплатити до ${Fmt.date(d.paymentDeadline)}';

  static String _routedText(VatRoutedCorrection c) =>
      '${c.number} від ${Fmt.date(c.date)} за '
      '${Period.tryParse(c.period)?.label.toLowerCase() ?? c.period} '
      '(${signedAmount(Decimal.tryParse(c.amount) ?? Decimal.zero)} грн)';

  void _openXml(BuildContext context, VatDeclaration d) => unawaited(
    showXmlViewer(
      context,
      title:
          'Декларація з ПДВ за '
          '${d.periodLabel} — XML',
      xml: d.xml,
      fileName: xmlFileName,
      note:
          'Перегляд рядків декларації, не для подання до ДПС. Файл J0200126 '
          'за XSD ДПС формує «Регламентована звітність» (кнопка «XML для '
          'ДПС»).',
    ),
  );

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final value = ref.watch(vatDeclarationProvider(_key));
    return Padding(
      padding: DsPage.body,
      child: AsyncView<VatDeclaration>(
        value: value,
        onRetry: () => _reload(ref),
        data: (d) => CallbackShortcuts(
          bindings: {_rowsKey: () => _openXml(context, d)},
          child: vatHeadOverTable(
            context,
            head: [
              Wrap(
                spacing: 12,
                runSpacing: 8,
                crossAxisAlignment: WrapCrossAlignment.center,
                children: [
                  Text(
                    _periodLine(d),
                    key: const Key('decl-period'),
                    style: DsText.strong(context),
                  ),
                  // The sums and the buttons keep together: where they do not
                  // fit beside the period, they all stand under it.
                  Wrap(
                    spacing: DsSpace.md,
                    runSpacing: DsSpace.sm,
                    crossAxisAlignment: WrapCrossAlignment.center,
                    children: [
                      _Total(
                        key: const Key('decl-payable'),
                        label: 'До сплати',
                        amount: d.payable,
                        highlight: true,
                      ),
                      _Total(
                        key: const Key('decl-refundable'),
                        label: 'До відшкодування / зарахування',
                        amount: d.refundable,
                      ),
                      // «Регламентована звітність» produces the file for the DPS
                      // (J0200126 per the XSD, with the journal of submissions);
                      // the rows here are for checking.
                      FilledButton.icon(
                        key: const Key('decl-regforms'),
                        onPressed: () => context.go(
                          AppRoutes.regformsPage(
                            module: 'vat',
                            form: d.dpsForm ?? 'J0200126',
                            period: d.reportPeriod,
                          ),
                        ),
                        icon: const Icon(DsIcons.upload),
                        label: const Text('XML для ДПС'),
                      ),
                      OutlinedButton.icon(
                        key: const Key('decl-xml'),
                        onPressed: () => _openXml(context, d),
                        icon: const Icon(DsIcons.code),
                        label: KeyLabel(
                          AppCommands.withKey(
                            context,
                            'Перегляд рядків',
                            _rowsKey,
                          ),
                        ),
                      ),
                      ToolbarIconButton(
                        tooltip: 'Оновити',
                        icon: DsIcons.refresh,
                        onPressed: () => _reload(ref),
                      ),
                    ],
                  ),
                ],
              ),
              if (d.filed?.differs ?? false)
                Padding(
                  padding: const EdgeInsets.only(top: 8),
                  child: VatFiledBanner(
                    org: org,
                    period: period,
                    filed: d.filed,
                    onNewReturn: () => _newReturn(context, d),
                  ),
                ),
              if (d.notes.isNotEmpty)
                Padding(
                  padding: const EdgeInsets.only(top: 8),
                  child: ServerNotices(
                    key: const Key('decl-notes'),
                    d.notes,
                    dense: true,
                  ),
                ),
              if (d.routedCorrections.isNotEmpty)
                Padding(
                  padding: const EdgeInsets.only(top: 8),
                  child: Text(
                    'У рядку 16.2 — уточнюючі розрахунки: '
                    '${d.routedCorrections.map(_routedText).join('; ')}',
                    key: const Key('decl-routed'),
                    style: Theme.of(context).textTheme.bodySmall,
                  ),
                ),
              const SizedBox(height: 12),
            ],
            table: _withSettings(
              ref,
              d,
              DsCard(
                clipBehavior: Clip.antiAlias,
                child: DenseTable<DeclarationLine>(
                  semanticsId: 'vat.declaration',
                  autofocus: true,
                  rows: d.lines,
                  emptyText: 'Декларація за період не містить рядків',
                  // The key columns: a phone keeps «Рядок», «Показник» and
                  // «ПДВ» in view, and the tax base column follows after
                  // scrolling; a wider window shows all of them in order.
                  columns: [
                    GridColumn(
                      id: 'code',
                      role: ColumnRole.code,
                      label: 'Рядок',
                      value: (l) => l.code,
                      card: RowCardPlace.title,
                    ),
                    GridColumn(
                      id: 'label',
                      label: 'Показник',
                      value: (l) => l.label,
                      flex: 5,
                      card: RowCardPlace.title,
                    ),
                    GridColumn(
                      id: 'base',
                      role: ColumnRole.amount,
                      label: 'Обсяг (база), грн',
                      value: (l) => Fmt.amount(l.base),
                    ),
                    GridColumn(
                      id: 'vat',
                      role: ColumnRole.amount,
                      label: 'ПДВ, грн',
                      value: (l) => Fmt.amount(l.vat),
                      card: RowCardPlace.amount,
                    ),
                  ],
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }

  /// The lines and, when the period has a negative value or settings, the
  /// «Від'ємне значення» block: beside them in a wide window, below them in a
  /// narrow one.
  Widget _withSettings(WidgetRef ref, VatDeclaration d, Widget table) {
    if (!showsReturnSettings(d)) return table;
    final block = SingleChildScrollView(
      child: VatReturnSettingsBlock(
        key: ValueKey('vat-settings-$org-$period'),
        org: org,
        period: period.toString(),
        declaration: d,
        onSaved: () => _reload(ref),
      ),
    );
    // One [Flex] for both directions: resizing the window keeps the block
    // (and its unsaved changes) in place.
    return LayoutBuilder(
      builder: (context, constraints) => Flex(
        direction: constraints.maxWidth >= 1100
            ? Axis.horizontal
            : Axis.vertical,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Expanded(flex: 3, child: table),
          const SizedBox.square(dimension: DsPage.gap),
          Expanded(flex: 2, child: block),
        ],
      ),
    );
  }
}

class _Total extends StatelessWidget {
  const _Total({
    super.key,
    required this.label,
    required this.amount,
    this.highlight = false,
  });

  final String label;
  final String amount;
  final bool highlight;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final nonZero = !(Decimal.tryParse(amount)?.isZero ?? true);
    return DsCard(
      color: highlight && nonZero ? theme.colorScheme.primaryContainer : null,
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 8),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          mainAxisSize: MainAxisSize.min,
          children: [
            Text(label, style: theme.textTheme.bodySmall),
            Text(
              '${Fmt.amount(amount)} грн',
              style: DsText.title(context).tabular,
            ),
          ],
        ),
      ),
    );
  }
}
