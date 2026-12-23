import 'dart:async';
import 'dart:convert';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:livr/livr.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/format/formatters.dart';
import '../../../core/json.dart';
import '../../../core/models/api_docs.dart';
import '../../../core/wire_enum.dart';
import '../../../core/models/meta.dart';
import '../../../core/models/sections.dart';
import '../../../core/providers.dart';
import '../../../core/rpc/rpc_client.dart';
import '../../../core/session.dart';
import '../../../core/ui/actions/action_buttons/action_buttons.dart';
import '../../../core/ui/actions/action_host/action_host.dart';
import '../../../core/ui/actions/app_action.dart';
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/async_view/async_view.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/form_builder/form_builder.dart';
import '../../../core/ui/page_frame/page_frame.dart';
import '../../../core/validation/form_validation.dart';
import '../../../core/validation/livr_messages.dart';
import '../../../core/validation/livr_rules.dart';
import '../../../core/validation/validation_errors.dart';
import '../../../shell/routes.dart';
import '../sections_provider.dart';
import '../../../core/session_epoch.dart';

/// A server method: a Method Object from the server's OpenRPC document, as
/// `api.method` returns it. It holds the one-line summary, whether the method
/// only reads, the LIVR schema of its params (rebuilt from each param's
/// `x-livr` rules, the ones the server validates them with) and the Ukrainian
/// names of the params.
class DiscoveredMethod {
  const DiscoveredMethod({
    required this.name,
    this.description = '',
    this.readOnly = false,
    this.input = const {},
    this.labels = const {},
  });

  factory DiscoveredMethod.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final input = <String, Object?>{};
    final labels = <String, String>{};
    for (final p in r.mapList('params')) {
      final param = JsonReader(p);
      final name = param.optString('name');
      if (name == null) continue;
      input[name] = p['x-livr'];
      if (param.optString('summary') case final label?) labels[name] = label;
    }
    return DiscoveredMethod(
      name: r.stringOr('name', ''),
      description: r.stringOr('summary', ''),
      readOnly:
          parseWire(ApiMethodKind.values, r.optString('x-kind')) ==
          ApiMethodKind.query,
      input: input,
      labels: labels,
    );
  }

  final String name;

  /// The method summary: one line without the params.
  final String description;

  /// The method only reads (`x-kind: QUERY`).
  final bool readOnly;
  final JsonMap input;

  /// The names of the params as the server gives them (`params[].summary`).
  final Map<String, String> labels;
}

/// The Method Object of one server method: `method` of `api.method {name}`. It
/// is the same object that `rpc.discover` lists (params with `x-livr`,
/// `summary`, `x-kind`), kilobytes instead of the whole document of megabytes.
/// Read once per method and session; `null` if the server has no such method
/// (1004), and then the form has no parameters.
final discoveredMethodProvider = FutureProvider.autoDispose
    .family<DiscoveredMethod?, String>((ref, name) async {
      keepForSession(ref);
      try {
        final r = asJsonMap(
          await ref.watch(rpcProvider).call('api.method', {'name': name}),
          'api.method',
        );
        final method = r['method'];
        if (method is! Map) return null;
        final d = DiscoveredMethod.fromJson(asJsonMap(method, 'api.method'));
        return d.name.isEmpty ? null : d;
      } on RpcException catch (e) {
        if (e.isNotFound) return null;
        rethrow;
      }
    });

/// Kind of a parameter of a processor, read from its LIVR rules.
enum ParamKind { org, period, date, boolean, choice, number, text, skip }

/// One parameter of a processor form.
class ProcessorParam {
  const ProcessorParam({
    required this.name,
    required this.kind,
    required this.required,
    this.choices = const [],
    this.defaultValue,
    this.serverLabel,
  });

  final String name;
  final ParamKind kind;
  final bool required;
  final List<String> choices;
  final Object? defaultValue;

  /// The name of the param from `api.method` (`params[].summary`).
  final String? serverLabel;

  String get label => serverLabel ?? processorParamLabels[name] ?? name;
}

/// Labels of the usual parameter names (as the server names them,
/// `engine/crates/engine/src/platform/api/usecase/messages.rs`).
const processorParamLabels = {
  'org': 'Організація',
  'date': 'Дата',
  'from': 'Початок періоду',
  'to': 'Кінець періоду',
  'period': 'Місяць',
  'year': 'Рік',
  'quarter': 'Квартал',
  'post': 'Провести',
  'save': 'Записати',
  'lock': 'Встановити дату заборони змін',
  'createDrafts': 'Створювати чернетки',
  'warehouse': 'Склад',
  'division': 'Підрозділ',
  'employee': 'Працівник',
  'kind': 'Вид',
  'status': 'Стан',
  'firstHalf': 'Перша половина місяця',
};

/// A method's parameters from its input schema (`api.method`); `labels` holds
/// the param names that the server gives.
List<ProcessorParam> processorParams(
  JsonMap input, {
  Map<String, String> labels = const {},
}) {
  final out = <ProcessorParam>[];
  for (final e in input.entries) {
    final rules = ruleList(e.value);
    final names = [for (final r in rules) r.$1];
    Object? def;
    List<String> choices = const [];
    for (final r in rules) {
      if (r.$1 == 'default') def = r.$2;
      if (r.$1 == 'one_of') {
        final args = r.$2;
        final list = args is List && args.length == 1 && args.first is List
            ? args.first as List
            : (args is List ? args : const <Object?>[]);
        choices = [for (final v in list) '$v'];
      }
    }
    final required = names.contains('required');
    final kind = switch (e.key) {
      'org' when names.contains('uuid') => ParamKind.org,
      _ when names.contains('period') => ParamKind.period,
      _ when names.contains('date') => ParamKind.date,
      _ when names.contains('boolean') => ParamKind.boolean,
      _ when choices.isNotEmpty => ParamKind.choice,
      _
          when names.any(
            (n) => const {
              'integer',
              'positive_integer',
              'amount',
              'qty',
              'price',
              'rate',
              'number',
              'decimal',
            }.contains(n),
          ) =>
        ParamKind.number,
      _
          when names.any(
            (n) => const {
              'any_object',
              'object',
              'nested_object',
              'list_of',
              'list_of_objects',
              'variable_object',
            }.contains(n),
          ) =>
        ParamKind.skip,
      _ => ParamKind.text,
    };
    out.add(
      ProcessorParam(
        name: e.key,
        kind: kind,
        required: required,
        choices: choices,
        defaultValue: def,
        serverLabel: labels[e.key],
      ),
    );
  }
  return out;
}

/// A module's «Обробка» that the client has no special screen for: the form is
/// built from its method's input schema (`api.method`), the organization and
/// the working period are filled in, the params are checked with the same LIVR
/// rules before the call, and the response is shown as a readable summary (a
/// module's new processor appears without changes in the client).
class ProcessorPage extends ConsumerWidget {
  const ProcessorPage({super.key, required this.section, required this.code});

  final String section;
  final String code;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final sections = ref.watch(sectionsProvider);
    return AsyncView(
      value: sections,
      onRetry: () => ref.invalidate(sectionsProvider),
      data: (list) {
        final s = list.where((s) => s.code == section).firstOrNull;
        final item = s?.items
            .where((i) => i.kind == MenuItemKind.processor && i.code == code)
            .firstOrNull;
        if (item == null || item.method == null) {
          return PageFrame(
            title: 'Обробка',
            child: EmptyState(
              icon: Icons.play_disabled_outlined,
              message: 'Обробку «$code» не знайдено в розділі.',
              action: FilledButton(
                onPressed: () => context.go(AppRoutes.section(section)),
                child: const Text('До розділу'),
              ),
            ),
          );
        }
        final name = item.method!;
        final provider = discoveredMethodProvider(name);
        return AsyncView(
          value: ref.watch(provider),
          onRetry: () => ref.invalidate(provider),
          data: (m) => _ProcessorForm(
            key: ValueKey('$section/$code'),
            sectionLabel: s!.label,
            sectionCode: s.code,
            item: item,
            method: m ?? DiscoveredMethod(name: name),
          ),
        );
      },
    );
  }
}

class _ProcessorForm extends ConsumerStatefulWidget {
  const _ProcessorForm({
    super.key,
    required this.sectionLabel,
    required this.sectionCode,
    required this.item,
    required this.method,
  });

  final String sectionLabel;
  final String sectionCode;
  final SectionItem item;
  final DiscoveredMethod method;

  @override
  ConsumerState<_ProcessorForm> createState() => _ProcessorFormState();
}

class _ProcessorFormState extends ConsumerState<_ProcessorForm> {
  late final List<ProcessorParam> _params = processorParams(
    widget.method.input,
    labels: widget.method.labels,
  );

  /// The form fields: the params but the organization (it is the working one)
  /// and those the form cannot edit (objects, lists).
  late final List<FieldMeta> _fields = [
    for (final p in _params)
      if (p.kind != ParamKind.org && p.kind != ParamKind.skip) _fieldOf(p),
  ];
  late final FormModel _model = FormModel(
    fields: _fields,
    initial: _initialValues(),
  );
  final _form = GlobalKey<FormBuilderState>();
  Object? _result;

  /// A param as a field of the form: its kind by the LIVR rules, its name
  /// from the server.
  static FieldMeta _fieldOf(ProcessorParam p) => FieldMeta(
    name: p.name,
    label: p.label,
    kind: switch (p.kind) {
      ParamKind.period => FieldKind.period,
      ParamKind.date => FieldKind.date,
      ParamKind.boolean => FieldKind.bool_,
      ParamKind.choice => FieldKind.enum_,
      ParamKind.number => FieldKind.decimal,
      _ => FieldKind.string,
    },
    required: p.required && p.kind != ParamKind.boolean,
    enumValues: [for (final c in p.choices) EnumValue(value: c, label: c)],
  );

  /// The preset of the menu item, the default of the method, the working
  /// period for a month or a date.
  Map<String, Object?> _initialValues() {
    final period = ref.read(workingPeriodProvider);
    return {
      for (final p in _params)
        if (p.kind != ParamKind.org && p.kind != ParamKind.skip)
          p.name:
              widget.item.params[p.name] ??
              p.defaultValue ??
              switch (p.kind) {
                ParamKind.period => period.fromIso.substring(0, 7),
                ParamKind.date => period.toIso,
                ParamKind.boolean => false,
                _ => null,
              },
    };
  }

  @override
  void dispose() {
    _model.dispose();
    super.dispose();
  }

  JsonMap _request(String? org) {
    final values = _model.values;
    return {
      for (final p in _params)
        if (p.kind == ParamKind.org)
          p.name: org
        else if (p.kind != ParamKind.skip)
          if (values[p.name] case final v?)
            if (v is! String || v.trim().isNotEmpty) p.name: v,
    };
  }

  /// Shows [errors] under the fields and puts the focus on the first one.
  void _showErrors(ValidationErrors errors) {
    _model.errors = errors;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _form.currentState?.focusFirstError();
    });
  }

  /// The params are checked against the method's rules first, and only then
  /// does a data-changing processor ask for confirmation: the question is not
  /// asked for params that would be rejected, so it is the action's own rather
  /// than the core's `confirm`.
  Future<String?> _run() async {
    final org = ref.read(activeOrgIdProvider);
    final params = _request(org);
    final validator = apiValidator(widget.method.input);
    if (validator != null) {
      final r = validator.validate(params);
      if (r is ValidationFailure) {
        final errors = translateLivrErrors(
          r.errors,
          widget.method.input,
          params,
          (path) => LivrFieldLabel(
            label: switch (path.whereType<FieldSeg>().firstOrNull?.name) {
              final n? => widget.method.labels[n] ?? processorParamLabels[n],
              null => null,
            },
          ),
        );
        _showErrors(
          ValidationErrors.of(
            clientValidationError([
              for (final e in errors)
                FieldMessage(field: e.path, message: e.message),
            ]),
          ),
        );
        return null;
      }
    }
    if (!widget.method.readOnly) {
      final ok = await showConfirmDialog(
        context,
        key: const Key('processor-confirm-dialog'),
        title: widget.item.label,
        message:
            'Обробка змінює дані бази (створює або проводить документи). '
            'Виконати?',
        confirmLabel: 'Виконати',
        confirmKey: const Key('processor-confirm'),
      );
      if (!ok || !mounted) return null;
    }
    _model.errors = null;
    try {
      final result = await ref
          .read(rpcProvider)
          .call(widget.method.name, params);
      if (mounted) {
        setState(() => _result = result ?? const <String, Object?>{});
      }
      return null;
    } on Object catch (e) {
      final errors = ValidationErrors.of(e);
      if (!mounted || errors.isEmpty) rethrow;
      _showErrors(errors);
      // A message that belongs to no field goes to the action's snack bar.
      final order = FormOrder(fields: [for (final f in _fields) f.name]);
      if (errors.unmapped(order).isNotEmpty) rethrow;
      return null;
    }
  }

  /// The processor's «Виконати»: the `run` command that the server gives the
  /// menu item (its label and hint), Ctrl+Enter.
  AppAction _runAction() {
    final command = widget.item.actions.where((c) => c.id == 'run').firstOrNull;
    return command == null
        ? AppAction(
            id: 'run',
            label: 'Виконати',
            icon: Icons.play_arrow,
            shortcut: AppCommands.submit,
            primary: true,
            run: _run,
          )
        : AppAction.fromCommand(
            command,
            icon: Icons.play_arrow,
            shortcut: AppCommands.submit,
            primary: true,
            run: _run,
          );
  }

  @override
  Widget build(BuildContext context) {
    final description = widget.item.hint ?? widget.method.description;
    final actions = [_runAction()];
    return ActionHost(
      actions: actions,
      // Esc goes back from a parameter too, as from the whole form: like the
      // frame's «←», it returns to the page underneath or, if the page was
      // opened directly, to its section (the parent route,
      // `PageBack.parentRoute`).
      child: CallbackShortcuts(
        bindings: {AppCommands.back: () => unawaited(PageBack.go(context))},
        child: PageFrame(
          title: widget.item.label,
          subtitle: '${widget.sectionLabel} › Обробки',
          // A parameter form: the first Tab goes to the parameters, not to «←»,
          // because the page holds the keyboard in its body.
          fieldsFirst: true,
          // Holds the page's keyboard from the moment it opens but is not a Tab
          // stop, so Shift+Tab from the first parameter goes to «←».
          child: Focus(
            autofocus: true,
            skipTraversal: true,
            child: SingleChildScrollView(
              padding: DsPage.body,
              child: Align(
                alignment: Alignment.topLeft,
                child: ConstrainedBox(
                  constraints: const BoxConstraints(maxWidth: 720),
                  child: ListenableBuilder(
                    listenable: _model,
                    builder: (context, _) => Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        if (description.isNotEmpty)
                          Padding(
                            padding: const EdgeInsets.only(bottom: 12),
                            child: Text(description),
                          ),
                        if (_fields.isNotEmpty) ...[
                          FormBuilder(
                            key: _form,
                            fields: _fields,
                            values: _model.values,
                            errors: _model.errors,
                            periods: true,
                            onChanged: _model.set,
                          ),
                          const SizedBox(height: 12),
                        ],
                        const ActionButtons(only: ['run']),
                        if (_result != null) ...[
                          const SizedBox(height: 16),
                          Text('Результат', style: DsText.title(context)),
                          const SizedBox(height: 8),
                          ProcessorResultView(result: _result),
                        ],
                      ],
                    ),
                  ),
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}

/// A readable view of a processor's answer: a message, counters and lists
/// as short tables, the rest as indented JSON.
class ProcessorResultView extends StatelessWidget {
  const ProcessorResultView({super.key, required this.result});

  final Object? result;

  @override
  Widget build(BuildContext context) {
    final r = result;
    final children = <Widget>[];
    if (r is Map) {
      for (final e in r.entries) {
        final v = e.value;
        if (v is List) {
          children.add(
            Text(
              '${processorParamLabels[e.key] ?? e.key}: ${v.length}',
              style: DsText.strong(context),
            ),
          );
          for (final item in v.take(50)) {
            children.add(
              Padding(
                padding: const EdgeInsets.only(left: 12, top: 2),
                child: SelectableText(_line(item), semanticsLabel: _line(item)),
              ),
            );
          }
          if (v.length > 50) {
            children.add(Text('… ще ${v.length - 50}'));
          }
        } else if (v is! Map) {
          children.add(
            SelectableText(
              '${processorParamLabels[e.key] ?? e.key}: ${_scalar(v)}',
              semanticsLabel:
                  '${processorParamLabels[e.key] ?? e.key}: ${_scalar(v)}',
            ),
          );
        }
      }
    }
    return Column(
      key: const Key('processor-result'),
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        ...children,
        ExpansionTile(
          tilePadding: EdgeInsets.zero,
          title: const Text('Повна відповідь сервера'),
          children: [
            SelectableText(
              const JsonEncoder.withIndent('  ').convert(r),
              semanticsLabel: const JsonEncoder.withIndent('  ').convert(r),
              style: DsText.mono(context),
            ),
          ],
        ),
      ],
    );
  }

  static String _scalar(Object? v) => switch (v) {
    true => 'так',
    false => 'ні',
    null => '—',
    _ => '$v',
  };

  static String _line(Object? item) {
    if (item is! Map) return _scalar(item);
    final parts = <String>[
      for (final key in const [
        'number',
        'date',
        'name',
        'label',
        'message',
        'amount',
        'total',
        'status',
      ])
        if (item[key] case final v? when '$v'.isNotEmpty)
          key == 'date' ? Fmt.date('$v') : '$v',
    ];
    return parts.isEmpty ? jsonEncode(item) : parts.join(' • ');
  }
}
