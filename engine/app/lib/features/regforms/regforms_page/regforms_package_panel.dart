import '../../../core/ui/tab_order.dart';

import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart' hide LoadingIndicator;

import '../../../core/models/models.dart';
import '../../../core/modules/active_modules.dart';
import '../../../core/ui/actions/action_buttons/action_buttons.dart';
import '../../../core/ui/actions/action_host/action_host.dart';
import '../../../core/ui/actions/app_action.dart';
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/app_dialog/app_dialog.dart';
import '../../../core/ui/async_view/async_view.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/error_view/error_view.dart';
import '../../../core/ui/first_focus.dart';
import '../../../core/ui/form_builder/form_builder.dart';
import '../../../core/validation/validation_errors.dart';
import '../../../shell/routes.dart';
import '../../../core/format/formatters.dart';
import '../../../core/ui/xml_viewer/xml_viewer.dart'
    show highlightXml, prettyXml;
import '../regform_slots.dart';
import '../regforms_api.dart';
import '../regforms_models.dart';
import '../regforms_output.dart';

/// Tabs of a package.
enum _PackageTab {
  figures('Показники'),
  issues('Перевірка'),
  xml('XML');

  const _PackageTab(this.label);

  final String label;
}

/// What the accountant sets in the package of a form: the kind of the return
/// and the values of its parameters. Whoever shows the panel keeps it, so that
/// a panel built again shows the same package.
class RegPackageChoice {
  RegPackageChoice({this.state});

  /// The kind of the return; when the form does not have it, its first.
  RegformDocState? state;

  /// The form's parameter values ([RegForm.params]) and their texts.
  final Map<String, Object?> params = {};
  final Map<String, String> paramReprs = {};
}

/// A form for one period: «Сформувати» (Ctrl+Enter) builds the package from the
/// books without saving anything, «Перевірити» checks each file again against
/// the DPS XSD, «Завантажити XML» (Ctrl+S) exports the file (a ZIP if there are
/// annexes) and records it in the journal, and «Друк» (Ctrl+P) prints the
/// values for reconciliation.
class RegPackagePanel extends ConsumerStatefulWidget {
  const RegPackagePanel({
    super.key,
    required this.org,
    required this.form,
    required this.period,
    required this.forms,
    required this.onClose,
    required this.onExported,
    this.docId,
    this.docLabel,
    required this.choice,
  });

  final CatalogItem org;
  final RegForm form;
  final RegPeriod period;
  final String? docId;
  final String? docLabel;

  /// What is set in the package; the panel writes the changes into it.
  final RegPackageChoice choice;

  /// All registered forms (titles and fields of annexes).
  final List<RegForm> forms;
  final VoidCallback onClose;
  final VoidCallback onExported;

  @override
  ConsumerState<RegPackagePanel> createState() => _RegPackagePanelState();
}

/// What the panel shows while an action of [id] does its work.
const _busyLabels = {
  'build': 'Формування…',
  'check': 'Перевірка…',
  'export': 'Вивантаження…',
  'print': 'Друк…',
};

class _RegPackagePanelState extends ConsumerState<RegPackagePanel> {
  RegformDocState get _state {
    final chosen = widget.choice.state;
    return chosen != null && widget.form.states.contains(chosen)
        ? chosen
        : widget.form.states.firstOrNull ?? RegformDocState.original;
  }

  _PackageTab _tab = _PackageTab.figures;
  int _file = 0;

  /// Result of «Перевірити» by file name: problems found by
  /// `regforms.validate` (empty: the file is valid).
  Map<String, List<RegViolation>>? _checked;
  RegDownload? _exported;
  bool _suggestNext = false;

  Map<String, Object?> get _params => widget.choice.params;
  Map<String, String> get _paramReprs => widget.choice.paramReprs;

  /// A required parameter is not chosen yet: the package is not built.
  List<String> get _missingParams => [
    for (final p in widget.form.params)
      if (p.required && (_params[p.name] ?? '') == '') p.label,
  ];

  /// The panel's package; `null` while a required parameter is not chosen.
  RegRequest? get _request => _missingParams.isNotEmpty
      ? null
      : RegRequest(
          org: widget.org.id!,
          form: widget.form.code,
          period: widget.period,
          state: _state,
          docId: widget.docId,
          params: Map.of(_params),
        );

  void _setParam(
    String name,
    Object? value,
    String? repr, {
    required bool commit,
  }) {
    if (!commit) return;
    setState(() {
      _params[name] = value;
      if (repr == null) {
        _paramReprs.remove(name);
      } else {
        _paramReprs[name] = repr;
      }
      _exported = null;
    });
  }

  /// Keyboard focus of the panel: Ctrl+Enter, Ctrl+S and Ctrl+P act on
  /// the opened package.
  final _focus = FocusNode(debugLabel: 'RegPackagePanel');

  /// The package's tab strip («Показники», «Перевірка», «XML»).
  final _tabsFocus = FocusNode(debugLabel: 'regforms-tabs');

  /// The parameters of the form (the community of a local tax).
  final _paramsFocus = FocusNode(
    debugLabel: 'regforms-params',
    canRequestFocus: false,
    skipTraversal: true,
  );

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback((_) => _focusContent());
  }

  /// As on every screen, the package opens with keyboard focus on a named
  /// control, not on the panel itself, which the agent and a screen reader see
  /// as a node without a name. Focus goes to the first parameter the form still
  /// needs, otherwise to its tab strip (← → switch tabs, Tab moves into the
  /// tab). Until the package is built, the panel holds the keys; a control the
  /// user has chosen in the meantime keeps the focus. The panel's keys
  /// (Ctrl+Enter, Ctrl+S, Ctrl+P) work from any of them.
  void _focusContent() {
    if (!mounted) return;
    if (_focus.hasFocus && !_focus.hasPrimaryFocus) return;
    final param = _missingParams.isEmpty
        ? null
        : firstTraversalNode(_paramsFocus);
    final target = param ?? (_tabsFocus.context != null ? _tabsFocus : _focus);
    target.requestFocus();
  }

  @override
  void dispose() {
    _focus.dispose();
    _tabsFocus.dispose();
    _paramsFocus.dispose();
    super.dispose();
  }

  /// The built package for [request]: the one on screen, or a new build.
  Future<RegBuild> _built(RegRequest request) =>
      ref.read(regBuildProvider(request).future);

  /// «Сформувати»: rebuilds the package; an error is shown in the panel.
  Future<String?> _rebuild(RegRequest request) async {
    setState(() => _exported = null);
    ref.invalidate(regBuildProvider(request));
    try {
      await _built(request);
    } on Object {
      // Shown by the panel (the error of the build).
    }
    return null;
  }

  /// Shows a built package (a new build, or the refresh after an export,
  /// which keeps the export note).
  void _apply(RegBuild b) {
    WidgetsBinding.instance.addPostFrameCallback((_) => _focusContent());
    setState(() {
      _checked = null;
      _file = 0;
      if (b.errors.isNotEmpty) _tab = _PackageTab.issues;
      // If the server says the period is already filed or exported
      // (`filedBefore`, which covers a «подано» mark too), propose the next
      // state the form allows (п. 50.1 ПКУ).
      _suggestNext =
          b.filedBefore != null &&
          _state == RegformDocState.original &&
          widget.form.states.length > 1;
    });
  }

  Future<String?> _check(RegRequest request) async {
    final api = ref.read(regformsApiProvider);
    final b = await _built(request);
    final out = <String, List<RegViolation>>{};
    for (final f in b.files) {
      // The text of the file: the server checks the schema, the characters
      // outside windows-1251 and the file name against the header.
      final r = await api.validate(xml: f.xml, fileName: f.fileName);
      out[f.fileName] = r.all;
    }
    if (!mounted) return null;
    setState(() {
      _checked = out;
      _tab = _PackageTab.issues;
    });
    return null;
  }

  Future<String?> _export(RegRequest request) async {
    // A declaration for a period that has not ended (п. 49.18 ПКУ) is exported
    // only on the accountant's confirmation. The file is saved once the server
    // has filed it, even if the panel is gone by then, so the services are read
    // before the first asynchronous gap.
    final api = ref.read(regformsApiProvider);
    final output = ref.read(regOutputProvider);
    final b = await _built(request);
    if (b.periodNotEnded case final warning?) {
      if (!mounted) return null;
      final go = await showConfirmDialog(
        context,
        key: const Key('regforms-period-not-ended-dialog'),
        title: 'Період ще не закінчився',
        message: warning,
        confirmLabel: 'Вивантажити все одно',
        confirmKey: const Key('regforms-period-not-ended-confirm'),
      );
      if (!go) return null;
    }
    // A warning the server exports only on the accountant's
    // confirmation (the VAT return that does not match the books)
    if (b.confirm.isNotEmpty) {
      if (!mounted) return null;
      final go = await showConfirmDialog(
        context,
        key: const Key('regforms-confirm-dialog'),
        title: 'Вивантажити, попри попередження?',
        message: b.confirm.join('\n\n'),
        confirmLabel: 'Вивантажити все одно',
        confirmKey: const Key('regforms-confirm-ok'),
      );
      if (!go) return null;
    }
    // Sends the texts and files the accountant saw: a warning changed since
    // then must be confirmed again (the server compares them word for word),
    // and different files are rejected.
    final d = await api.export(request, b);
    final message = await output.save(
      d.fileName,
      decodeDownload(d),
      d.contentType,
    );
    widget.onExported();
    if (!mounted) return message;
    // The journal now holds the filed report, so what the modules show above
    // the package is rebuilt (the VAT return warning).
    final ctx = _panelContext(locked: true);
    for (final p in _panels) {
      p.afterExport?.call(ref, ctx);
    }
    setState(() => _exported = d);
    // The journal now has the document, so the next build shows it as the
    // previous one and the numbering moves on.
    ref.invalidate(regBuildProvider(request));
    return message;
  }

  Future<String?> _print(RegRequest request) async {
    final output = ref.read(regOutputProvider);
    final b = await _built(request);
    final html = regPackageHtml(
      build: b,
      forms: widget.forms,
      generatedAt: DateTime.now(),
      orgName: widget.org.name,
      orgCode: widget.org.data['edrpou']?.toString(),
    );
    return output.print(html);
  }

  void _setState(RegformDocState s) {
    if (s == _state) return;
    setState(() {
      widget.choice.state = s;
      _suggestNext = false;
      _exported = null;
    });
  }

  List<AppAction> _actions(RegRequest? request, RegBuild? b) {
    final missing = request == null
        ? 'Оберіть ${_missingParams.join(', ')}'
        : null;
    return [
      AppAction(
        id: 'build',
        label: 'Сформувати',
        icon: Icons.play_arrow,
        shortcut: AppCommands.submit,
        primary: true,
        enabled: request != null,
        disabledReason: missing,
        run: () => _rebuild(request!),
      ),
      AppAction(
        id: 'check',
        label: 'Перевірити',
        icon: Icons.rule,
        enabled: request != null,
        disabledReason: missing,
        run: () => _check(request!),
      ),
      AppAction(
        id: 'export',
        label: (b?.files.length ?? 1) > 1
            ? 'Завантажити ZIP'
            : 'Завантажити XML',
        icon: Icons.download,
        shortcut: AppCommands.save,
        enabled: request != null && (b == null || b.ok),
        disabledReason: missing ?? 'Форма має помилки: вивантаження неможливе',
        run: () => _export(request!),
      ),
      AppAction(
        id: 'print',
        label: 'Друк',
        icon: Icons.print_outlined,
        shortcut: AppCommands.print,
        enabled: request != null,
        disabledReason: missing,
        run: () => _print(request!),
      ),
    ];
  }

  @override
  Widget build(BuildContext context) {
    final request = _request;
    final AsyncValue<RegBuild>? built = request == null
        ? null
        : ref.watch(regBuildProvider(request));
    if (request != null) {
      ref.listen(regBuildProvider(request), (_, next) {
        if (next case AsyncData(:final value)) _apply(value);
      });
    }
    final b = built?.value;
    return ActionHost(
      actions: _actions(request, b),
      child: TabOrder.fieldsFirst(
        Focus(
          focusNode: _focus,
          child: Listener(
            // A click anywhere in the panel keeps the shortcuts on it.
            onPointerDown: (_) {
              if (!_focus.hasFocus) _focus.requestFocus();
            },
            child: ValueListenableBuilder<int>(
              // A dialog opened by the running action hides its progress.
              valueListenable: DialogHost.openCount,
              builder: (context, _, _) {
                final host = ActionHost.of(context);
                final building = built?.isLoading ?? false;
                final busy = host.busy && !host.waitsForDialog
                    ? _busyLabels[host.busyId]
                    : building
                    ? _busyLabels['build']
                    : null;
                return _content(
                  context,
                  b,
                  error: built != null && built.hasError && !building
                      ? built.error
                      : null,
                  busy: busy,
                  locked: host.busy || building,
                );
              },
            ),
          ),
        ),
      ),
    );
  }

  Widget _content(
    BuildContext context,
    RegBuild? b, {
    required Object? error,
    required String? busy,
    required bool locked,
  }) {
    final theme = Theme.of(context);
    // In a phone window, portrait or landscape, the header, actions and notes
    // take most of the height, so the panel scrolls as one page with the
    // figures following them, instead of a fixed head above a strip of figures
    // (on a landscape phone, no strip at all).
    final scrollAll = regPhoneWindow(context);
    final Widget? tabBody = b == null
        ? null
        : TabKeys.controlled(
            count: _PackageTab.values.length,
            selected: _tab.index,
            onSelected: _selectTab,
            child: _tabBody(context, b, scroll: !scrollAll),
          );
    final children = <Widget>[
      Padding(
        padding: const EdgeInsets.fromLTRB(
          DsSpace.xl,
          DsSpace.lg,
          DsSpace.md,
          DsSpace.xs,
        ),
        child: Row(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Expanded(
              // `status:regforms-package`: the form and the period shown
              child: withSemanticsId(
                'status:regforms-package',
                Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    SectionTitle('${widget.form.code} ${widget.form.title}'),
                    Text(
                      [
                        widget.period.label,
                        ?widget.docLabel,
                        if (b?.deadline case final d?)
                          'граничний строк подання — ${Fmt.date(d)}'
                              '${b!.afterDeadline ? ' (минув)' : ''}',
                      ].join(' • '),
                      key: const Key('regforms-package-period'),
                      style: theme.textTheme.bodySmall,
                    ),
                  ],
                ),
              ),
            ),
            ToolbarIconButton(
              key: const Key('regforms-package-close'),
              tooltip: AppCommands.withKey(
                context,
                'Закрити',
                const SingleActivator(LogicalKeyboardKey.escape),
              ),
              icon: Icons.close,
              onPressed: widget.onClose,
            ),
          ],
        ),
      ),
      if (widget.form.params.isNotEmpty)
        Focus(
          focusNode: _paramsFocus,
          child: Padding(
            key: const Key('regforms-params'),
            padding: const EdgeInsets.symmetric(
              horizontal: DsSpace.xl,
              vertical: DsSpace.xs,
            ),
            child: FormBuilder(
              fields: widget.form.params,
              values: _params,
              reprs: _paramReprs,
              org: widget.org.id,
              readOnly: locked,
              onChanged: (name, value, {repr, required commit}) =>
                  _setParam(name, value, repr, commit: commit),
            ),
          ),
        ),
      if (_missingParams.isNotEmpty)
        _Note(
          key: const Key('regforms-params-note'),
          tone: StatusTone.info,
          text:
              'Оберіть ${_missingParams.join(', ')}: декларацію подають '
              'окремо за кожною громадою.',
        ),
      if (widget.form.states.length > 1)
        Padding(
          padding: const EdgeInsets.symmetric(horizontal: DsSpace.xl),
          child: AppSegmented<RegformDocState>(
            key: const Key('regforms-state'),
            // `tab:regforms-state-<original|newReport|clarifying>`
            segments: [
              for (final s in widget.form.states)
                AppSegment(s, s.label, key: Key('regforms-state-${s.tabId}')),
            ],
            selected: _state,
            onChanged: locked ? null : _setState,
          ),
        ),
      if (b?.periodNotEnded case final warning?)
        _Note(
          key: const Key('regforms-period-not-ended'),
          tone: StatusTone.warning,
          text: warning,
        ),
      if (b != null && b.confirm.isNotEmpty)
        _Note(
          key: const Key('regforms-confirm-note'),
          tone: StatusTone.warning,
          text:
              'Вивантаження — лише з вашим підтвердженням: '
              '${b.confirm.join(' ')}',
        ),
      if (b?.deadlineNote case final note?)
        _Note(
          key: const Key('regforms-deadline-note'),
          tone: StatusTone.info,
          text: note,
        ),
      if (_suggestNext && b?.filedBefore != null)
        _Note(
          key: const Key('regforms-filed-note'),
          tone: StatusTone.info,
          text:
              'Звітний документ за цей період уже подано чи вивантажено '
              '(${b!.filedBefore}). '
              'Щоб виправити його до граничного строку подання, '
              'сформуйте «Звітний новий», після строку — «Уточнюючий» '
              '(п. 50.1 ПКУ). Повторно вивантажити звітний не можна.',
        ),
      // The strips of the form's module (regformPanel), such as the warning
      // that the VAT return was filed with other figures.
      for (final p in _panels) ?p.banner?.call(_panelContext(locked: locked)),
      Padding(
        padding: const EdgeInsets.symmetric(
          horizontal: DsSpace.xl,
          vertical: DsSpace.md,
        ),
        child: Wrap(
          spacing: DsSpace.md,
          runSpacing: DsSpace.md,
          crossAxisAlignment: WrapCrossAlignment.center,
          children: [
            const ActionButtons(),
            if (busy != null)
              Row(
                mainAxisSize: MainAxisSize.min,
                children: [
                  const DsSpinner(),
                  const SizedBox(width: DsSpace.sm),
                  Text(busy),
                ],
              ),
          ],
        ),
      ),
      if (error != null)
        Padding(
          padding: const EdgeInsets.symmetric(horizontal: DsSpace.xl),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              ErrorPanel(error: error, compact: true),
              // Header details (the tax office, codes, signatories) are entered
              // in the organization card.
              if (ValidationErrors.of(error).all
                  .any((m) => m.key.startsWith('organization.')))
                keyedAction(
                  OutlinedButton.icon(
                    key: const Key('regforms-open-org'),
                    onPressed: () => context.go(
                      AppRoutes.catalogItem('organization', widget.org.id!),
                    ),
                    icon: const Icon(Icons.domain),
                    label: const Text('Відкрити картку організації'),
                  ),
                ),
            ],
          ),
        ),
      if (_exported case final d?)
        _Note(
          key: const Key('regforms-exported-note'),
          tone: StatusTone.success,
          text:
              'Вивантажено ${d.fileName}. Файл записано в журнал подань; '
              'підпишіть його КЕП і подайте через Електронний кабінет '
              'або програму звітності.',
        ),
      if (b != null) ...[
        _Summary(result: b),
        AppTabBar(
          key: const Key('regforms-tabs'),
          focusNode: _tabsFocus,
          tabs: [
            for (final t in _PackageTab.values)
              AppTab(
                t.label,
                key: Key('regforms-tab-${t.name}'),
                count: t == _PackageTab.issues && b.issues.isNotEmpty
                    ? b.issues.length
                    : null,
              ),
          ],
          selected: _tab.index,
          onSelected: _selectTab,
        ),
        if (scrollAll)
          AppTabSwitch(index: _tab.index, child: tabBody!)
        else
          Expanded(
            child: AppTabSwitch(index: _tab.index, child: tabBody!),
          ),
      ] else if (busy != null)
        scrollAll
            ? const LoadingIndicator()
            : const Expanded(child: LoadingIndicator())
      else if (!scrollAll)
        const Expanded(child: SizedBox()),
    ];
    if (scrollAll) {
      return SingleChildScrollView(
        key: const Key('regforms-package'),
        padding: const EdgeInsets.only(bottom: DsSpace.xl),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: children,
        ),
      );
    }
    return Column(
      key: const Key('regforms-package'),
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: children,
    );
  }

  Widget _filePicker(RegBuild b) {
    if (b.files.length < 2) return const SizedBox.shrink();
    return AppTabBar(
      dense: true,
      tabs: [
        for (var i = 0; i < b.files.length; i++)
          AppTab(
            '${b.files[i].roleLabel}: ${b.files[i].form}',
            key: Key('regforms-file-${b.files[i].form}-$i'),
          ),
      ],
      selected: _file.clamp(0, b.files.length - 1),
      onSelected: (i) => setState(() => _file = i),
    );
  }

  /// What the module of the form adds to its package (regformPanel).
  List<RegformPanel> get _panels =>
      regformPanelsOf(ref.read(activeModulesProvider), widget.form.module);

  /// What a module's panel receives; [locked] means the package cannot be
  /// switched to another state.
  RegformContext _panelContext({required bool locked}) => RegformContext(
    org: widget.org.id!,
    form: widget.form,
    period: widget.period,
    docId: widget.docId,
    switchToNewReport: () {
      if (!locked && widget.form.states.contains(RegformDocState.new_)) {
        _setState(RegformDocState.new_);
      }
    },
  );

  void _selectTab(int i) => setState(() => _tab = _PackageTab.values[i]);

  /// The tab body. With [scroll] it fills the rest of the panel and scrolls
  /// itself; otherwise it is as tall as its content (the whole panel scrolls,
  /// [regPhoneWindow]).
  Widget _tabBody(BuildContext context, RegBuild b, {required bool scroll}) {
    Widget fill(Widget child) => scroll ? Expanded(child: child) : child;
    final file = b.files.isEmpty
        ? null
        : b.files[_file.clamp(0, b.files.length - 1)];
    const none = Padding(
      padding: EdgeInsets.all(DsSpace.xl),
      child: Center(child: Text('Файлів немає')),
    );
    return switch (_tab) {
      _PackageTab.figures => Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          _filePicker(b),
          fill(
            file == null
                ? none
                : _ValuesTable(file: file, forms: widget.forms, scroll: scroll),
          ),
        ],
      ),
      _PackageTab.issues => _IssuesView(
        result: b,
        checked: _checked,
        scroll: scroll,
        onOpenOrg: () =>
            context.go(AppRoutes.catalogItem('organization', widget.org.id!)),
      ),
      _PackageTab.xml => Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          _filePicker(b),
          fill(file == null ? none : _XmlView(file: file, scroll: scroll)),
        ],
      ),
    };
  }
}

class _Summary extends StatelessWidget {
  const _Summary({required this.result});

  final RegBuild result;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final errors = result.errors.length;
    final warnings = result.warnings.length;
    final ok = result.ok;
    final color = theme.colorScheme.toneColor(
      !ok
          ? StatusTone.error
          : warnings > 0
          ? StatusTone.warning
          : StatusTone.success,
    );
    return Padding(
      padding: const EdgeInsets.fromLTRB(DsSpace.xl, 0, DsSpace.xl, DsSpace.xs),
      child: Row(
        children: [
          Icon(
            ok ? Icons.check_circle_outline : Icons.error_outline,
            size: DsSize.iconMd,
            color: color,
          ),
          const SizedBox(width: DsSpace.sm),
          Expanded(
            // `status:regforms-summary`
            child: withSemanticsId(
              'status:regforms-summary',
              Text(
                key: const Key('regforms-summary'),
                [
                  ok
                      ? 'Форму сформовано без помилок'
                      : 'Помилок: $errors — вивантаження неможливе',
                  if (warnings > 0) 'попереджень: $warnings',
                  '${result.state.label}'
                      '${result.cDocType > 0 ? ' № ${result.cDocType}' : ''}',
                  if (result.files.isNotEmpty) 'файлів: ${result.files.length}',
                ].join(' • '),
                style: TextStyle(color: color),
              ),
            ),
          ),
        ],
      ),
    );
  }
}

class _Note extends StatelessWidget {
  const _Note({super.key, required this.tone, required this.text});

  final StatusTone tone;
  final String text;

  /// With a text key the note is `status:<key>` in the semantics tree.
  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.fromLTRB(DsSpace.xl, DsSpace.md, DsSpace.xl, 0),
    child: withSemanticsId(
      keyedId('status', key),
      NoticeBanner(tone: tone, text: text),
    ),
  );
}

class _ValuesTable extends StatelessWidget {
  const _ValuesTable({
    required this.file,
    required this.forms,
    required this.scroll,
  });

  final RegFile file;
  final List<RegForm> forms;

  /// The table scrolls itself (it fills the panel); otherwise it is as tall
  /// as its rows.
  final bool scroll;

  String _text(Object? v, String tag) =>
      regValueText(v, tag: tag, type: file.fieldTypes[tag]);

  @override
  Widget build(BuildContext context) {
    final figures = regFigures(file, forms);
    final mono = DsText.mono(context);
    // On a phone a long value (an address, an e-mail) takes at most a third of
    // the row; the figure's line keeps the rest, so words wrap instead of
    // breaking one letter per line.
    final phone = regPhoneWindow(context);
    final TableColumnWidth valueWidth = phone
        ? const MinColumnWidth(
            IntrinsicColumnWidth(),
            FractionColumnWidth(1 / 3),
          )
        : const IntrinsicColumnWidth();
    final minor = SectionTitle.styleOf(context, minor: true);
    Widget heading(String text, {Key? key}) => Padding(
      padding: const EdgeInsets.only(top: DsSpace.lg, bottom: DsSpace.xs),
      child: Text(text, key: key, style: minor),
    );
    final graphs = figures.graphs;
    final single = figures.lines.any((l) => l.byGraph.isEmpty);
    return _scrollOrColumn(
      key: const Key('regforms-values'),
      scroll: scroll,
      children: [
        // `status:regforms-file`: the form and the file shown
        withSemanticsId(
          'status:regforms-file',
          Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              SectionTitle('${file.roleLabel}: ${file.form} ${file.title}'),
              // The label: a selectable text without one is empty in the
              // browser's tree.
              SelectableText(
                file.fileName,
                style: mono,
                semanticsLabel: file.fileName,
              ),
            ],
          ),
        ),
        const SizedBox(height: DsSpace.md),
        if (figures.isEmpty)
          const Text('Показників немає: форма не містить ненульових значень.'),
        // The lines of the official form, by graphs when the lines have several
        // (the months of a quarter in F0500111).
        if (figures.lines.isNotEmpty)
          _phoneWide(
            phone,
            SimpleTable(
              key: const Key('regforms-lines'),
              selectable: true,
              // `grid:regforms.values/<row>/<line|label|value|tag|g<graph>>`
              semanticsId: 'regforms.values',
              columns: [
                const SimpleColumn(
                  'Рядок',
                  width: IntrinsicColumnWidth(),
                  id: 'line',
                ),
                const SimpleColumn('Показник', id: 'label'),
                for (final g in graphs)
                  SimpleColumn(
                    regGraphHeading(g),
                    width: valueWidth,
                    numeric: true,
                    id: 'g${g.code}',
                  ),
                if (single || graphs.isEmpty)
                  SimpleColumn(
                    'Значення',
                    width: valueWidth,
                    numeric: true,
                    id: 'value',
                  ),
                if (single || graphs.isEmpty)
                  const SimpleColumn(
                    'Поле',
                    width: IntrinsicColumnWidth(),
                    id: 'tag',
                  ),
              ],
              rows: [
                for (final l in figures.lines)
                  [
                    SimpleCell(l.line),
                    SimpleCell(l.label),
                    for (final g in graphs)
                      SimpleCell(
                        l.byGraph[g.code] == null
                            ? ''
                            : _text(
                                l.byGraph[g.code]!.value,
                                l.byGraph[g.code]!.tag,
                              ),
                      ),
                    if (single || graphs.isEmpty) ...[
                      SimpleCell(l.tag == null ? '' : _text(l.value, l.tag!)),
                      SimpleCell(l.tag ?? '', code: true),
                    ],
                  ],
              ],
            ),
          ),
        // Each table of the official form separately, with its name and
        // sections (Д1: таблиці 1.1 і 2.1).
        for (final (ti, t) in figures.tables.indexed) ...[
          heading(t.title, key: Key('regforms-table-$ti')),
          for (final (si, sec) in t.sections.indexed) ...[
            if (sec.title.isNotEmpty) Text(sec.title),
            SingleChildScrollView(
              scrollDirection: Axis.horizontal,
              child: SimpleTable(
                selectable: true,
                // `grid:regforms.rows/<row>/<tag of the column>` (the first
                // table), `grid:regforms.rows.<t>.<s>/…` (the others)
                semanticsId: ti == 0 && si == 0
                    ? 'regforms.rows'
                    : 'regforms.rows.$ti.$si',
                columns: [
                  const SimpleColumn(
                    '№',
                    width: IntrinsicColumnWidth(),
                    id: 'n',
                  ),
                  for (final c in t.columns)
                    SimpleColumn(
                      {if (c.heading.isNotEmpty) c.heading, c.tag}.join('\n'),
                      width: const IntrinsicColumnWidth(),
                      numeric: true,
                      id: c.tag,
                    ),
                ],
                rows: [
                  for (final r in sec.rows)
                    [
                      SimpleCell('$r'),
                      for (final c in t.columns)
                        SimpleCell(_text(file.data.rows[c.tag]?[r], c.tag)),
                    ],
                ],
              ),
            ),
          ],
        ],
        // Fields the module has not described yet, shown by their tags.
        if (figures.undescribed.isNotEmpty) ...[
          heading('Поля без опису бланка'),
          _phoneWide(
            phone,
            SimpleTable(
              selectable: true,
              // `grid:regforms.undescribed/<row>/<tag|value>`
              semanticsId: 'regforms.undescribed',
              columns: [
                const SimpleColumn(
                  'Поле',
                  width: IntrinsicColumnWidth(),
                  id: 'tag',
                ),
                SimpleColumn(
                  'Значення',
                  width: valueWidth,
                  numeric: true,
                  id: 'value',
                ),
              ],
              rows: [
                for (final u in figures.undescribed)
                  [
                    SimpleCell(u.tag, code: true),
                    SimpleCell(_text(u.value, u.tag)),
                  ],
              ],
            ),
          ),
        ],
        if (figures.requisites.isNotEmpty) ...[
          heading('Реквізити', key: const Key('regforms-requisites')),
          _phoneWide(
            phone,
            SimpleTable(
              selectable: true,
              // `grid:regforms.requisites/<row>/<name|value>`
              semanticsId: 'regforms.requisites',
              columns: [
                const SimpleColumn(
                  'Поле',
                  width: IntrinsicColumnWidth(),
                  id: 'name',
                ),
                SimpleColumn('Значення', width: valueWidth, id: 'value'),
              ],
              rows: [
                for (final u in figures.requisites)
                  [SimpleCell(u.name), SimpleCell(_text(u.value, u.tag))],
              ],
            ),
          ),
        ],
      ],
    );
  }
}

/// Tags of `DECLARHEAD`/`DECLARBODY` that `regforms` fills from the
/// organization card («Стандартні поля тіла»).
const _orgTags = {
  'TIN',
  'C_REG',
  'C_RAJ',
  'C_STI_ORIG',
  'HNAME',
  'HTIN',
  'HNPDV',
  'HLOC',
  'HZIP',
  'HTEL',
  'HEMAIL',
  'HSTI',
  'HKVED',
  'HKATOTTG',
  'HKOATUU',
  'HKOPFG',
  'HBOS',
  'HKBOS',
  'HBUH',
  'HKBUH',
};

class _IssuesView extends StatelessWidget {
  const _IssuesView({
    required this.result,
    required this.checked,
    required this.onOpenOrg,
    required this.scroll,
  });

  /// The list scrolls itself; otherwise it is as tall as its entries.
  final bool scroll;
  final RegBuild result;
  final VoidCallback onOpenOrg;
  final Map<String, List<RegViolation>>? checked;

  // `grid:regforms.issues`: the problems of the form, or that it has none.
  @override
  Widget build(BuildContext context) =>
      withSemanticsId('grid:regforms.issues', _issues(context));

  Widget _issues(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    return _scrollOrColumn(
      key: const Key('regforms-issues'),
      scroll: scroll,
      children: [
        if (result.issues.isEmpty)
          Text(
            'Помилок і попереджень немає: дані, арифметичні контролі форми '
            'й схема XSD ${regRecipientOf(result.form)} пройдені.',
          ),
        // The header details are filled from the organization card.
        if (result.issues.any((i) => _orgTags.contains(i.field)))
          Padding(
            padding: const EdgeInsets.only(bottom: DsSpace.md),
            child: Wrap(
              spacing: DsSpace.md,
              crossAxisAlignment: WrapCrossAlignment.center,
              children: [
                const Text(
                  'Реквізити платника й підписантів (назва, коди, ДПІ, '
                  'ПІБ і РНОКПП керівника та бухгалтера) програма бере з '
                  'картки організації.',
                ),
                keyedAction(
                  OutlinedButton.icon(
                    key: const Key('regforms-issues-open-org'),
                    onPressed: onOpenOrg,
                    icon: const Icon(Icons.domain),
                    label: const Text('Відкрити картку організації'),
                  ),
                ),
              ],
            ),
          ),
        // `grid:regforms.issues/<position>`: a problem of the form
        for (final (p, i) in result.issues.indexed)
          withSemanticsId(
            'grid:regforms.issues/$p',
            ListTile(
              dense: true,
              leading: Icon(
                i.isError ? Icons.error_outline : Icons.warning_amber_outlined,
                color: scheme.toneColor(
                  i.isError ? StatusTone.error : StatusTone.warning,
                ),
                semanticLabel: i.isError ? 'Помилка' : 'Попередження',
              ),
              title: SelectableText(i.message, semanticsLabel: i.message),
              subtitle: Text(
                [
                  i.sourceLabel,
                  i.form,
                  if (i.place.isNotEmpty) i.place,
                ].join(' • '),
              ),
              // The card the remark is about: it exists, and the remark leads
              // to it.
              trailing: switch (i.link) {
                final RegIssueLink l => keyedAction(
                  TextButton.icon(
                    key: Key('regforms-issue-open-$p'),
                    onPressed: () =>
                        context.go(AppRoutes.catalogItem(l.catalogType, l.id)),
                    icon: const Icon(Icons.open_in_new),
                    label: const Text('Відкрити картку'),
                  ),
                ),
                null => null,
              },
            ),
          ),
        if (checked case final c?) ...[
          const Divider(),
          Text('Перевірка файлів', style: SectionTitle.styleOf(context)),
          // `status:regforms-checked-<file>`: the check of a file
          for (final e in c.entries) _checkedFile(e, scheme),
        ],
      ],
    );
  }

  Widget _checkedFile(
    MapEntry<String, List<RegViolation>> e,
    ColorScheme scheme,
  ) => withSemanticsId(
    'status:regforms-checked-${e.key}',
    ListTile(
      key: Key('regforms-checked-${e.key}'),
      dense: true,
      leading: Icon(
        e.value.isEmpty ? Icons.verified_outlined : Icons.error_outline,
        color: scheme.toneColor(
          e.value.isEmpty ? StatusTone.success : StatusTone.error,
        ),
      ),
      title: Text(e.key),
      subtitle: Text(
        e.value.isEmpty
            ? 'Файл відповідає XSD-схемі ${regRecipientOf(e.key)}, кодування windows-1251, '
                  'ім\'я файлу відповідає заголовку'
            : e.value
                  .map(
                    (v) => v.field == null || v.field!.isEmpty
                        ? v.message
                        : '${v.field}: ${v.message}',
                  )
                  .join('\n'),
      ),
    ),
  );
}

class _XmlView extends StatelessWidget {
  const _XmlView({required this.file, required this.scroll});

  final RegFile file;

  /// The text scrolls itself; otherwise it is as tall as the text.
  final bool scroll;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final pretty = prettyXml(file.xml);
    final text = SelectableText.rich(
      TextSpan(
        style: DsText.mono(context),
        children: highlightXml(pretty, theme.colorScheme),
      ),
      semanticsLabel: pretty,
    );
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Padding(
          padding: const EdgeInsets.fromLTRB(
            DsSpace.xl,
            DsSpace.md,
            DsSpace.xl,
            0,
          ),
          child: Row(
            children: [
              Expanded(
                child: Text(
                  '${file.fileName} — перегляд з відступами; у файлі XML '
                  'записано одним рядком у кодуванні windows-1251',
                  style: theme.textTheme.bodySmall,
                ),
              ),
              ToolbarIconButton(
                tooltip: 'Копіювати XML',
                icon: Icons.copy,
                onPressed: () async {
                  await Clipboard.setData(ClipboardData(text: file.xml));
                  if (context.mounted) {
                    showInfoSnack(context, 'XML скопійовано в буфер обміну');
                  }
                },
              ),
            ],
          ),
        ),
        if (scroll)
          Expanded(
            child: SingleChildScrollView(
              key: const Key('regforms-xml'),
              padding: const EdgeInsets.all(DsSpace.xl),
              child: text,
            ),
          )
        else
          Padding(
            key: const Key('regforms-xml'),
            padding: const EdgeInsets.all(DsSpace.xl),
            child: text,
          ),
      ],
    );
  }
}

/// The window of a phone, held upright or landscape: its shorter side is
/// narrower than [DsBreakpoint.phone]. The package then scrolls as one
/// page (`RegPackagePanel`).
bool regPhoneWindow(BuildContext context) =>
    DsBreakpoint.isPhone(MediaQuery.sizeOf(context).shortestSide);

/// [children] in a list that scrolls itself ([scroll]) or in a column as
/// tall as they are, with the padding of a tab of the package.
Widget _scrollOrColumn({
  required Key key,
  required bool scroll,
  required List<Widget> children,
}) => scroll
    ? ListView(
        key: key,
        padding: const EdgeInsets.all(DsSpace.xl),
        children: children,
      )
    : Padding(
        key: key,
        padding: const EdgeInsets.all(DsSpace.xl),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: children,
        ),
      );

/// Minimum width of a file's figures on a phone: the line (≈ 60), the field (≈
/// 110), the figure and the value (≈ 170 each, the value a third of the table),
/// so the label and the value wrap at words, not letters.
const _valuesMinWidth = 520.0;

/// The figures [table]; on a phone ([phone]) narrower than [_valuesMinWidth],
/// it keeps that width and scrolls sideways.
Widget _phoneWide(bool phone, Widget table) {
  if (!phone) return table;
  return LayoutBuilder(
    builder: (context, box) {
      if (!box.maxWidth.isFinite || box.maxWidth >= _valuesMinWidth) {
        return table;
      }
      return SingleChildScrollView(
        scrollDirection: Axis.horizontal,
        child: SizedBox(width: _valuesMinWidth, child: table),
      );
    },
  );
}
