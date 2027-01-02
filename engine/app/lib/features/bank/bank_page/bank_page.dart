import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/form_grid/form_body.dart';

import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/format/formatters.dart';
import '../../../core/models/models.dart';
import '../../../core/providers.dart';
import '../../../core/session.dart';
import '../../../core/theme/app_theme.dart';
import '../../../core/ui/actions/action_buttons/action_buttons.dart';
import '../../../core/ui/actions/action_menu/action_menu.dart';
import '../../../core/ui/actions/action_host/action_host.dart';
import '../../../core/ui/actions/app_action.dart';
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/async_view/async_view.dart';
import '../../../core/ui/dense_table/dense_table.dart';
import '../../../core/ui/error_view/error_view.dart';
import '../../../core/ui/fields/field_editor/field_editor.dart';
import '../../../core/ui/page_frame/page_frame.dart';
import '../../../core/ui/tab_order.dart';
import '../../../shell/routes.dart';
import '../../documents/made_documents.dart';
import '../../sections/recent_documents.dart';
import '../bank_api.dart';
import '../bank_export_dialog/bank_export_dialog.dart';
import '../bank_models.dart';
import '../../../core/ui/statement_file.dart';

/// Catalog of bank accounts (mod-cash).
const bankAccountCatalog = 'bank_account';

const _bankAccountField = FieldMeta(
  name: 'bankAccount',
  label: 'Банківський рахунок',
  kind: FieldKind.ref,
  refType: bankAccountCatalog,
  required: true,
);

/// Document created by the import, as shown in the result table.
class CreatedDocRow {
  const CreatedDocRow({
    required this.id,
    required this.typeLabel,
    required this.number,
    required this.date,
    required this.counterparty,
    required this.total,
    required this.status,
    this.error,
  });

  final String id;
  final String typeLabel;
  final String number;
  final String date;
  final String counterparty;
  final String? total;
  final DocStatus? status;
  final String? error;
}

/// «Банк»: imports a 1CClientBankExchange statement, previews the recognition
/// result, creates draft documents and gives access to them.
///
/// Keys: Ctrl+O chooses a file, Ctrl+Enter creates documents, Enter on a
/// created document opens it.
class BankPage extends ConsumerStatefulWidget {
  const BankPage({super.key});

  @override
  ConsumerState<BankPage> createState() => _BankPageState();
}

class _BankPageState extends ConsumerState<BankPage>
    with MadeDocuments<BankPage> {
  String? _account;
  String? _accountRepr;
  PickedFile? _file;
  String? _fileError;

  bool _post = false;

  /// «Створити нових контрагентів» is off by default: a counterparty is a
  /// record in the database, and the import help says nothing about creating
  /// them automatically. The server has the same default
  /// (`createCounterparties: false`).
  bool _createCounterparties = false;

  /// «Які файли підходять» is open.
  bool _formats = false;
  ImportResult? _imported;
  List<CreatedDocRow> _created = const [];

  @override
  void initState() {
    super.initState();
    unawaited(_preselectAccount());
  }

  String? get _org => ref.read(activeOrgIdProvider);

  /// What to recognise, `null` until the account and a valid file are
  /// chosen.
  StatementSource? get _source {
    final org = _org;
    final account = _account;
    final file = _file;
    if (org == null || account == null || file == null || _fileError != null) {
      return null;
    }
    return (org: org, bankAccount: account, content: file.bytes);
  }

  /// The recognised statement (`null` before a file); after the import it is
  /// recognised again: its lines are then in the books.
  AsyncValue<StatementPreview>? _preview() {
    final source = _source;
    return source == null ? null : ref.watch(statementPreviewProvider(source));
  }

  /// Picks the only bank account, otherwise the main one: a current account in
  /// hryvnia (not «Валютний рахунок USD»), so that the usual case needs no
  /// extra step.
  Future<void> _preselectAccount() async {
    try {
      final org = await ref.read(activeOrganizationFutureProvider);
      if (org?.id == null || !mounted) return;
      final page = await ref
          .read(apiProvider)
          .catalogList(type: bankAccountCatalog, org: org!.id, limit: 50);
      final accounts = [
        for (final a in page.items)
          if (!a.deletionMark && !a.isGroup) a,
      ];
      if (!mounted || _account != null || accounts.isEmpty) return;
      final uah = accounts.length == 1 ? null : await _hryvniaId();
      if (!mounted || _account != null) return;
      final chosen = accounts.length == 1
          ? accounts.first
          : preferredBankAccount(accounts, hryvnia: uah);
      if (chosen?.id == null) return;
      setState(() {
        _account = chosen!.id;
        _accountRepr = chosen.display;
      });
    } on Object {
      // The picker still works; preselection is a convenience only.
    }
  }

  /// Id of the hryvnia in the «Валюти» catalog, `null` when unknown.
  Future<String?> _hryvniaId() async {
    try {
      final national = (await ref.read(metaModelProvider.future))
          .nationalCurrency;
      if (!mounted) return null;
      final page = await ref
          .read(apiProvider)
          .catalogList(type: 'currency', limit: 200);
      return page.items.where((c) => c.code == national).firstOrNull?.id;
    } on Object {
      return null;
    }
  }

  void _resetResults() {
    _imported = null;
    _created = const [];
  }

  /// «Завантажити виписку»: a file that is not a statement is refused locally,
  /// a valid one is recognised ([statementPreviewProvider]).
  Future<String?> _chooseFile() async {
    final file = await ref.read(statementPickerProvider)();
    if (file == null || !mounted) return null;
    final error = validateStatementFile(file.bytes);
    setState(() {
      _file = file;
      _fileError = error;
      _resetResults();
    });
    return null;
  }

  /// «Вивантажити платежі…»: the payment instructions of the account into a
  /// file for the client-bank (`cash.bankPayments.export`); the message names
  /// the file and the warnings.
  Future<String?> _exportPayments() async {
    final org = _org;
    if (org == null) return null;
    final period = ref.read(workingPeriodProvider);
    return showBankExportDialog(
      context,
      org: org,
      from: period.fromIso,
      to: period.toIso,
      bankAccount: _account,
      bankAccountRepr: _accountRepr,
    );
  }

  /// «Розпізнати ще раз».
  void _parseAgain() {
    final source = _source;
    if (source == null) return;
    setState(_resetResults);
    ref.invalidate(statementPreviewProvider(source));
  }

  /// Why «Створити документи» is unavailable, `null` when it is.
  String? _importBlocked(AsyncValue<StatementPreview>? preview) {
    if (_account == null) return 'Оберіть банківський рахунок';
    if (_file == null || _fileError != null) return 'Оберіть файл виписки';
    final lines = preview?.value?.lines;
    if (lines == null) return 'Виписку ще розпізнають';
    if (!lines.any((l) => l.willImport)) {
      return 'У виписці немає нових рядків для створення документів';
    }
    return null;
  }

  Future<String?> _import() async {
    final source = _source!;
    final api = ref.read(bankApiProvider);
    final types =
        ref.read(documentTypesProvider).value ?? const <DocumentTypeMeta>[];
    final result = await api.importStatement(
      org: source.org,
      bankAccount: source.bankAccount,
      content: source.content,
      post: _post,
      createCounterparties: _createCounterparties,
    );
    final docs = await api.loadDocuments(result.created);
    if (!mounted) return null;
    // The import reports what it wrote; the lines are recognized anew.
    ref.invalidate(statementPreviewProvider(source));
    setState(() {
      _imported = result;
      _created = [for (final d in docs) _row(d, types)];
    });
    return importSummary(result);
  }

  @override
  List<String> get madeDocuments => [for (final r in _created) r.id];

  @override
  Future<void> rereadMade(List<String> ids) async {
    final types =
        ref.read(documentTypesProvider).value ?? const <DocumentTypeMeta>[];
    final docs = await ref.read(bankApiProvider).loadDocuments(ids);
    if (!mounted) return;
    // A document that cannot be read this time keeps the row it had.
    final read = {
      for (final d in docs)
        if (d.doc != null) d.id: _row(d, types),
    };
    setState(() => _created = [for (final r in _created) read[r.id] ?? r]);
  }

  CreatedDocRow _row(
    ({String id, Document? doc, String? error}) d,
    List<DocumentTypeMeta> types,
  ) {
    final doc = d.doc;
    if (doc == null) {
      return CreatedDocRow(
        id: d.id,
        typeLabel: '',
        number: '',
        date: '',
        counterparty: '',
        total: null,
        status: null,
        error: d.error,
      );
    }
    final meta = types.where((t) => t.code == doc.type).firstOrNull;
    final label = doc.extra['typeLabel']?.toString() ?? meta?.label ?? doc.type;
    return CreatedDocRow(
      id: d.id,
      typeLabel: label,
      number: doc.number ?? '',
      date: doc.date,
      // The other party of the deal, for whichever document the line became.
      counterparty: doc.partyName(meta),
      total: doc.totals['total'] ?? doc.totals['amount'],
      status: doc.status,
    );
  }

  /// Handles Ctrl+Enter («Створити документи») before the screen draws the
  /// action's button, while there are no statement lines yet: shows a snack
  /// with [reason] («Оберіть файл виписки»), as the key of a disabled action
  /// would. Also handles the numeric keypad Enter, as `ActionHost` does.
  KeyEventResult _importNotYet(KeyEvent event, String? reason) {
    if (event is KeyUpEvent || reason == null) return KeyEventResult.ignored;
    final keyboard = HardwareKeyboard.instance;
    const numpad = PrimaryActivator(LogicalKeyboardKey.numpadEnter);
    if (!AppCommands.submit.accepts(event, keyboard) &&
        !numpad.accepts(event, keyboard)) {
      return KeyEventResult.ignored;
    }
    if (event is KeyDownEvent) {
      showSnack(context, reason, tone: StatusTone.warning, replace: true);
    }
    return KeyEventResult.handled;
  }

  void _newStatement() {
    _file = null;
    _fileError = null;
    _resetResults();
  }

  @override
  Widget build(BuildContext context) {
    followMade();
    ref.listen(activeOrgIdProvider, (prev, next) {
      if (prev == next) return;
      setState(() {
        _account = null;
        _accountRepr = null;
        _newStatement();
      });
      unawaited(_preselectAccount());
    });
    final org = ref.watch(activeOrganizationProvider);
    final preview = _preview();
    final blocked = _importBlocked(preview);
    // «Створити документи» exists only while the screen draws its button, that
    // is, with statement lines (`_content`). Before a file is chosen it would
    // be the only «⋮» entry, unavailable, and on a phone «⋮» would take a
    // separate row for it.
    final drawsImport =
        _imported != null ||
        (preview?.value?.lines != null &&
            !(preview!.hasError && !preview.isLoading));
    return ActionHost(
      actions: [
        AppAction(
          id: 'chooseFile',
          label: 'Завантажити виписку',
          icon: DsIcons.upload,
          shortcut: const PrimaryActivator(LogicalKeyboardKey.keyO),
          // The first step. With a statement on the screen the step is
          // «Створити документи», and after it there is none.
          primary: true,
          quiet: drawsImport,
          run: _chooseFile,
        ),
        AppAction(
          id: 'exportPayments',
          label: 'Вивантажити платежі…',
          icon: DsIcons.download,
          hint:
              'Списання з банківського рахунку за період — у файл для клієнт-банку '
              '(«1С — Клієнт банку» або CSV)',
          run: _exportPayments,
        ),
        if (_imported == null && drawsImport)
          AppAction(
            id: 'import',
            label: 'Створити документи',
            icon: DsIcons.checks,
            primary: true,
            shortcut: AppCommands.submit,
            enabled: blocked == null,
            disabledReason: blocked,
            run: _import,
          )
        else if (_imported != null)
          AppAction(
            id: 'newStatement',
            label: 'Нова виписка',
            icon: DsIcons.reset,
            run: () async {
              setState(_newStatement);
              return null;
            },
          ),
      ],
      child: Focus(
        autofocus: true,
        // While «Створити документи» is not yet an action, Ctrl+Enter says why,
        // like the key of an unavailable action, so the screen's shortcut is
        // not silently lost.
        onKeyEvent: drawsImport
            ? null
            : (_, event) => _importNotYet(event, blocked),
        child: PageFrame(
          title: 'Банк',
          subtitle:
              'Імпорт виписки з клієнт-банку і вивантаження платежів до нього',
          actions: [
            OutlinedButton(
              onPressed: () => context.go(
                AppRoutes.documentJournal(type: 'cash.bank_receipt'),
              ),
              child: const Text('Надходження'),
            ),
            OutlinedButton(
              onPressed: () => context.go(
                AppRoutes.documentJournal(type: 'cash.bank_payment'),
              ),
              child: const Text('Списання'),
            ),
            OutlinedButton(
              onPressed: () =>
                  context.go(AppRoutes.report('cash.bank_statement')),
              child: const Text('Виписка банку'),
            ),
          ],
          child: AsyncView(
            value: org,
            onRetry: () => ref.invalidate(organizationsProvider),
            data: (o) => o?.id == null
                ? const EmptyState(
                    icon: DsIcons.companyOff,
                    message:
                        'Немає організацій. Створіть організацію в довідниках.',
                  )
                : Builder(
                    builder: (context) => _body(context, o!.id!, preview),
                  ),
          ),
        ),
      ),
    );
  }

  Widget _body(
    BuildContext context,
    String org,
    AsyncValue<StatementPreview>? preview,
  ) {
    final theme = Theme.of(context);
    final file = _file;
    final host = ActionHost.of(context);
    // The export runs in its own dialog, so no statement progress shows behind
    // it.
    final busy =
        (host.busy && host.busyId != 'exportPayments') ||
        (preview?.isLoading ?? false);
    return Padding(
      padding: DsPage.body,
      child: _headOverContent(
        context,
        head: [
          // Fields first: the account, then the buttons of the row.
          TabOrder.fieldsFirst(
            Wrap(
              spacing: 12,
              runSpacing: 8,
              crossAxisAlignment: WrapCrossAlignment.end,
              children: [
                SizedBox(
                  width: 340,
                  child: FieldEditor(
                    key: ValueKey('bank-account:$org:$_account'),
                    meta: _bankAccountField,
                    value: _account,
                    repr: _accountRepr,
                    org: org,
                    onChanged: (v, r, {required commit}) {
                      if (!commit) return;
                      setState(() {
                        _account = v?.toString();
                        _accountRepr = r;
                        _resetResults();
                      });
                    },
                  ),
                ),
                const ActionButtons(only: ['chooseFile', 'exportPayments']),
                // «⋮» holds actions without their own button (currently none:
                // «Створити документи» is an action only while it has its
                // button).
                TabOrder.afterFields(const ActionMoreButton()),
                if (file != null)
                  Text(
                    '${file.name} • ${file.sizeLabel}',
                    key: const Key('bank-file-name'),
                    style: const TextStyle(fontWeight: DsFontWeight.strong),
                  ),
                if (file != null && _fileError == null)
                  TabOrder.afterFields(
                    ToolbarIconButton(
                      tooltip: 'Розпізнати ще раз',
                      icon: DsIcons.refresh,
                      onPressed: busy || _account == null ? null : _parseAgain,
                    ),
                  ),
              ],
            ),
          ),
          if (_fileError != null)
            Padding(
              padding: const EdgeInsets.only(top: 8),
              child: Text(
                _fileError!,
                key: const Key('bank-file-error'),
                style: TextStyle(color: theme.colorScheme.error),
              ),
            ),
          if (file != null && _fileError == null && _account == null)
            Padding(
              padding: const EdgeInsets.only(top: 8),
              child: Text(
                'Оберіть банківський рахунок, на який отримано виписку.',
                style: TextStyle(color: theme.colorScheme.warning),
              ),
            ),
          const SizedBox(height: 8),
          BusyBar(busy: busy),
        ],
        table: _content(context, org, preview, busy: busy),
      ),
    );
  }

  Widget _content(
    BuildContext context,
    String org,
    AsyncValue<StatementPreview>? preview, {
    required bool busy,
  }) {
    if (preview != null && preview.hasError && !preview.isLoading) {
      return ErrorPanel(error: preview.error!, onRetry: _parseAgain);
    }
    final lines = preview?.value?.lines;
    if (lines == null && busy) {
      return const EmptyState(
        icon: DsIcons.bank,
        message: 'Розпізнавання виписки…',
      );
    }
    if (lines == null) {
      // Before a file is chosen: what to do, and the latest bank documents
      // so that the screen is not empty.
      final theme = Theme.of(context);
      return Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Padding(
            padding: const EdgeInsets.symmetric(vertical: 8),
            child: Text(
              'Оберіть рахунок і файл виписки з клієнт-банку. '
              'Система розпізнає контрагентів за ЄДРПОУ та IBAN, податки, '
              'комісії й оплати рахунків.',
              key: const Key('bank-hint'),
              style: theme.textTheme.bodyMedium,
            ),
          ),
          Align(
            alignment: AlignmentDirectional.centerStart,
            child: TextButton.icon(
              key: const Key('bank-formats'),
              onPressed: () => setState(() => _formats = !_formats),
              icon: Icon(_formats ? DsIcons.chevronUp : DsIcons.chevronDown),
              label: const Text('Які файли підходять'),
            ),
          ),
          if (_formats)
            Padding(
              padding: const EdgeInsets.only(bottom: DsSpace.md),
              child: Text(
                'Текстовий файл 1CClientBankExchange («1С — Клієнт банку») '
                'у кодуванні CP1251 або UTF-8.',
                key: const Key('bank-formats-text'),
                style: theme.textTheme.bodyMedium,
              ),
            ),
          SectionTitle('Останні банківські документи'),
          const SizedBox(height: 4),
          Expanded(
            child: DsCard(
              clipBehavior: Clip.antiAlias,
              child: RecentDocumentsTable(
                key: ValueKey('bank-recent:$org'),
                org: org,
                types: const ['cash.bank_receipt', 'cash.bank_payment'],
                limit: 10,
                emptyText: 'Банківських документів ще немає',
              ),
            ),
          ),
        ],
      );
    }
    final server = preview?.value?.summary;
    final summary = StatementSummary(lines, server);
    final checks = preview?.value?.checks ?? const <Diagnostic>[];
    final scheme = Theme.of(context).colorScheme;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (server != null)
          Padding(
            padding: const EdgeInsets.only(bottom: 4),
            child: Text(
              statementHeaderText(server),
              key: const Key('bank-file-summary'),
              style: Theme.of(context).textTheme.bodySmall,
            ),
          ),
        for (final c in checks)
          if (c.severity != DiagnosticSeverity.info)
            Padding(
              padding: const EdgeInsets.only(bottom: 4),
              child: Row(
                key: Key('bank-check-${c.code}'),
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Icon(
                    c.severity == DiagnosticSeverity.error
                        ? DsIcons.error
                        : DsIcons.warning,
                    size: 16,
                    color: c.severity == DiagnosticSeverity.error
                        ? scheme.error
                        : scheme.warning,
                  ),
                  const SizedBox(width: 6),
                  Expanded(child: Text(c.message)),
                ],
              ),
            ),
        Wrap(
          spacing: 16,
          runSpacing: 8,
          crossAxisAlignment: WrapCrossAlignment.end,
          children: [
            Text(
              'Рядків: ${summary.count} • Розпізнано: ${summary.recognized} '
              '(${summary.recognizedPercent} %)'
              '${summary.incoming == null ? '' : ' • Надходження: ${Fmt.amount(summary.incoming)}'}'
              '${summary.outgoing == null ? '' : ' • Списання: ${Fmt.amount(summary.outgoing)}'}',
              key: const Key('bank-summary'),
            ),
            if (_imported == null) ...[
              DsCheckboxField.inline(
                key: const Key('bank-post'),
                label: 'Провести створені документи',
                value: _post,
                onChanged: busy ? null : (v) => setState(() => _post = v),
              ),
              // Shown only when a new line has no counterparty known to the
              // database.
              if (lines.any(
                (l) => l.willImport && l.match.kind == MatchKind.none,
              ))
                DsCheckboxField.inline(
                  key: const Key('bank-create-counterparties'),
                  label: 'Створити нових контрагентів',
                  tooltip:
                      'Для платника чи отримувача з невідомим кодом ЄДРПОУ '
                      'або РНОКПП програма створить картку контрагента з '
                      'назвою й рахунком з виписки',
                  value: _createCounterparties,
                  onChanged: busy
                      ? null
                      : (v) => setState(() => _createCounterparties = v),
                ),
            ],
            const ActionButtons(only: ['import', 'newStatement']),
          ],
        ),
        const SizedBox(height: 8),
        Expanded(
          flex: 3,
          child: DsCard(
            clipBehavior: Clip.antiAlias,
            child: _PreviewTable(
              lines: lines,
              newCounterparties: {...?_imported?.counterparties},
            ),
          ),
        ),
        if (_imported != null) ...[
          const SizedBox(height: 12),
          Row(
            children: [
              SectionTitle('Створені документи'),
              const SizedBox(width: 12),
              Text(
                AppCommands.byInput(
                  context,
                  keys: 'Enter або подвійне клацання — відкрити документ',
                  touch: 'Торкніться рядка, щоб відкрити документ',
                ),
                style: Theme.of(context).textTheme.bodySmall,
              ),
            ],
          ),
          const SizedBox(height: 4),
          Expanded(
            flex: 2,
            child: DsCard(
              clipBehavior: Clip.antiAlias,
              child: _CreatedTable(
                rows: _created,
                onOpen: (r) => unawaited(openMade(r.id)),
              ),
            ),
          ),
          for (final err in _imported!.errors)
            Padding(
              padding: const EdgeInsets.only(top: 4),
              child: Text(
                err.line == null
                    ? err.message
                    : 'Рядок ${err.line}: ${err.message}',
                style: TextStyle(color: Theme.of(context).colorScheme.error),
              ),
            ),
          for (final s in _imported!.skipped)
            Padding(
              padding: const EdgeInsets.only(top: 4),
              child: Text(
                s.line == null
                    ? 'Пропущено: ${s.reason}'
                    : 'Пропущено рядок ${s.line}: ${s.reason}',
                style: TextStyle(color: Theme.of(context).colorScheme.warning),
              ),
            ),
        ],
      ],
    );
  }
}

class _PreviewTable extends ConsumerWidget {
  const _PreviewTable({required this.lines, this.newCounterparties = const {}});

  final List<StatementLine> lines;

  /// The counterparties the import has just made.
  final Set<String> newCounterparties;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final types =
        ref.watch(documentTypesProvider).value ?? const <DocumentTypeMeta>[];
    String docTypeLabel(String? code) => code == null
        ? ''
        : types.where((t) => t.code == code).firstOrNull?.label ?? code;
    final scheme = Theme.of(context).colorScheme;
    return DenseTable<StatementLine>(
      semanticsId: 'bank.lines',
      rows: lines,
      emptyText: 'Виписка не містить операцій',
      rowTextStyle: (context, l) => l.match.isRecognized && l.willImport
          ? null
          : TextStyle(color: scheme.onSurfaceVariant),
      columns: [
        GridColumn(
          id: 'index',
          role: ColumnRole.code,
          label: '№',
          value: (l) => '${l.index}',
        ),
        GridColumn(
          id: 'statusText',
          role: ColumnRole.code,
          label: 'Стан',
          value: (l) => l.statusText,
        ),
        GridColumn(
          id: 'date',
          role: ColumnRole.date,
          label: 'Дата',
          value: (l) => Fmt.date(l.date),
        ),
        GridColumn(
          id: 'direction',
          role: ColumnRole.code,
          label: 'Напрям',
          value: (l) => l.direction.label,
          builder: (context, l) => _DirectionCell(direction: l.direction),
        ),
        GridColumn(
          id: 'amount',
          role: ColumnRole.amount,
          label: 'Сума',
          value: (l) => Fmt.amount(l.amount),
        ),
        GridColumn(
          id: 'counterparty',
          role: ColumnRole.name,
          label: 'Контрагент',
          value: (l) => l.counterparty,
          flex: 2,
          // A counterparty the import has just created gets a marker before the
          // name, so the name keeps the narrow column.
          builder: (context, l) =>
              l.match.createdCounterparty ||
                  newCounterparties.contains(l.counterpartyId)
              ? Row(
                  children: [
                    Tooltip(
                      key: Key('bank-new-counterparty-${l.index}'),
                      message: 'Новий контрагент: його створив імпорт',
                      child: Icon(
                        DsIcons.personAdd,
                        size: DsSize.iconSm,
                        color: scheme.toneColor(StatusTone.success),
                        semanticLabel: 'Новий контрагент',
                      ),
                    ),
                    const SizedBox(width: DsSpace.xs),
                    Flexible(
                      child: Text(
                        l.counterparty,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: const TextStyle(fontWeight: DsFontWeight.strong),
                      ),
                    ),
                  ],
                )
              : Text(
                  l.counterparty,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                ),
        ),
        GridColumn(
          id: 'purpose',
          role: ColumnRole.name,
          label: 'Призначення',
          value: (l) => l.purpose,
          flex: 3,
        ),
        GridColumn(
          id: 'matchKind',
          label: 'Розпізнано як',
          value: (l) => l.match.kindLabel,
          flex: 2,
        ),
        GridColumn(
          id: 'document',
          label: 'Документ',
          value: (l) => [
            docTypeLabel(l.match.docType),
            if ((l.match.operation ?? '').isNotEmpty) l.match.operation!,
          ].where((t) => t.isNotEmpty).join(': '),
          flex: 2,
        ),
        GridColumn(
          id: 'confidence',
          role: ColumnRole.code,
          label: 'Впевненість',
          value: (l) => l.match.confidenceText,
          builder: (context, l) => ConfidenceBar(match: l.match),
        ),
        GridColumn(
          id: 'match',
          label: 'Пояснення',
          value: (l) => l.match.reason,
          flex: 3,
        ),
      ],
    );
  }
}

class _DirectionCell extends StatelessWidget {
  const _DirectionCell({required this.direction});

  final TxDirection direction;

  @override
  Widget build(BuildContext context) {
    final (icon, tone) = switch (direction) {
      TxDirection.incoming => (DsIcons.incoming, StatusTone.success),
      TxDirection.outgoing => (DsIcons.outgoing, StatusTone.error),
      TxDirection.unknown => (DsIcons.help, StatusTone.neutral),
    };
    final color = Theme.of(context).colorScheme.toneColor(tone);
    return Row(
      mainAxisSize: MainAxisSize.min,
      children: [
        Icon(icon, size: 14, color: color),
        const SizedBox(width: 4),
        Flexible(
          child: Text(
            direction.label,
            maxLines: 1,
            overflow: TextOverflow.ellipsis,
          ),
        ),
      ],
    );
  }
}

/// Confidence of a match as a small bar plus percent.
class ConfidenceBar extends StatelessWidget {
  const ConfidenceBar({super.key, required this.match});

  final LineMatch match;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final c = match.confidence;
    if (c == null || !match.isRecognized) return const SizedBox.shrink();
    final color = scheme.toneColor(switch (match.level) {
      ConfidenceLevel.high => StatusTone.success,
      ConfidenceLevel.medium => StatusTone.warning,
      ConfidenceLevel.low || ConfidenceLevel.none => StatusTone.error,
    });
    // Integer percent for the bar width; the value is already a fraction.
    final percent = Fmt.wholePercent(c);
    return Tooltip(
      message: match.reason.isEmpty ? match.kindLabel : match.reason,
      child: Row(
        children: [
          Expanded(
            child: ClipRRect(
              borderRadius: BorderRadius.circular(DsRadius.bar),
              child: LinearProgressIndicator(
                value: percent / 100,
                minHeight: 6,
                color: color,
                backgroundColor: scheme.surfaceContainerHighest,
              ),
            ),
          ),
          const SizedBox(width: 6),
          SizedBox(
            width: 40,
            child: Text(
              match.confidenceText,
              textAlign: TextAlign.right,
              style: const TextStyle(fontFeatures: AppTheme.tabularFigures),
            ),
          ),
        ],
      ),
    );
  }
}

class _CreatedTable extends StatelessWidget {
  const _CreatedTable({required this.rows, required this.onOpen});

  final List<CreatedDocRow> rows;
  final ValueChanged<CreatedDocRow> onOpen;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    return DenseTable<CreatedDocRow>(
      semanticsId: 'bank.created',
      autofocus: true,
      rows: rows,
      emptyText: 'Жодного документа не створено',
      onActivate: (_, r) => onOpen(r),
      rowTextStyle: (context, r) =>
          r.error == null ? null : TextStyle(color: scheme.error),
      columns: [
        GridColumn(
          id: 'typeLabel',
          label: 'Вид',
          value: (r) => r.typeLabel,
          flex: 2,
        ),
        GridColumn(
          id: 'number',
          role: ColumnRole.code,
          label: DocNumber.label,
          value: (r) => r.number,
        ),
        GridColumn(
          id: 'date',
          role: ColumnRole.date,
          label: 'Дата',
          value: (r) => Fmt.date(r.date),
        ),
        GridColumn(
          id: 'counterparty',
          label: 'Контрагент',
          value: (r) => r.error ?? r.counterparty,
          flex: 3,
        ),
        GridColumn(
          id: 'total',
          role: ColumnRole.amount,
          label: 'Сума',
          value: (r) => Fmt.amount(r.total),
        ),
        GridColumn(
          id: 'status',
          role: ColumnRole.code,
          label: 'Стан',
          value: (r) => r.status?.label ?? '',
        ),
      ],
    );
  }
}

/// `UA… (UAH) • 01.03.2026–31.03.2026 • Залишок: 20 000,00 → 6 950,00 •
/// Нових: 9, уже в обліку: 0`.
String statementHeaderText(ServerStatementSummary s) {
  final parts = <String>[
    if (s.iban.isNotEmpty)
      s.currency.isEmpty ? s.iban : '${s.iban} (${s.currency})',
    if (s.periodFrom != null || s.periodTo != null)
      '${Fmt.date(s.periodFrom)}–${Fmt.date(s.periodTo)}',
    if (s.openingBalance != null || s.closingBalance != null)
      'Залишок: ${Fmt.amount(s.openingBalance)} → ${Fmt.amount(s.closingBalance)}',
    'Нових: ${s.fresh}, уже в обліку: ${s.duplicates}',
  ];
  return parts.join(' • ');
}

/// Snack text after an import: created / posted / skipped / failed counts,
/// and the counterparties the import made.
String importSummary(ImportResult r) {
  final counterparties = r.counterparties.length;
  final parts = <String>[
    'Створено документів: ${r.created.length}',
    if (counterparties > 0) 'нових контрагентів: $counterparties',
    if (r.posted.isNotEmpty) 'проведено: ${r.posted.length}',
    if (r.skipped.isNotEmpty) 'пропущено рядків: ${r.skipped.length}',
    if (r.errors.isNotEmpty) 'з помилками: ${r.errors.length}',
  ];
  return parts.join(', ');
}

/// Returns the main bank account among [accounts]: a current account in hryvnia
/// (or without a currency), otherwise any current one; `null` if there is no
/// current account (a СЕА ПДВ or deposit account is never guessed).
CatalogItem? preferredBankAccount(
  List<CatalogItem> accounts, {
  String? hryvnia,
}) {
  bool current(CatalogItem a) => switch (a.data['kind']) {
    null => true,
    final kind => BankAccountKind.parse(kind) == BankAccountKind.current,
  };
  bool inHryvnia(CatalogItem a) {
    final c = a.data['currency'];
    return c == null || c == '' || (hryvnia != null && c == hryvnia);
  }

  return accounts.where((a) => current(a) && inHryvnia(a)).firstOrNull ??
      accounts.where(current).firstOrNull;
}

/// Places [head] (the account, the file, the notes) above [content] (the recent
/// documents, the statement lines and the documents created from them), which
/// takes the rest of the page.
///
/// In a phone window, portrait or landscape (its shorter side is narrower than
/// [DsBreakpoint.phone]), the head and the content scroll together
/// ([FormBody]). In landscape the head alone is about as tall as the page, so
/// the content keeps the height of two tables ([DsForm.tableMinHeight] each)
/// and the head scrolls away above it.
Widget _headOverContent(
  BuildContext context, {
  required List<Widget> head,
  required Widget table,
}) {
  if (DsBreakpoint.isPhone(MediaQuery.sizeOf(context).shortestSide)) {
    return FormBody(
      fields: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: head,
      ),
      rest: table,
      restMinHeight: 2 * DsForm.tableMinHeight,
    );
  }
  return Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      ...head,
      Expanded(child: table),
    ],
  );
}
