import 'package:material_ui/material_ui.dart';

import '../json.dart';
import '../ui/ds/icons/ds_icons.dart';
import '../ui/ds/icons/glass_icon/glass_icon.dart';
import '../ui/ds/tokens/ds_sections.dart';
import 'actions.dart';
import 'server_enums.g.dart';
import 'target.dart';

// The accounting area of a section and the kind of an entry of it
// (`MenuItemKind`: a journal, a catalog, a report, a processor) are generated.
export 'server_enums.g.dart' show AccountingArea, MenuItemKind;

/// One link of a section group.
class SectionItem {
  const SectionItem({
    required this.kind,
    required this.code,
    required this.label,
    this.create = false,
    this.params = const {},
    this.route,
    this.method,
    this.hint,
    this.onMonth = false,
    this.visible = true,
    this.actions = const [],
  });

  /// Returns `null` for an entry of a kind from a newer server, which this
  /// client cannot open; the menu leaves it out.
  static SectionItem? fromJson(JsonMap json) {
    final r = JsonReader(json);
    final kind = MenuItemKind.parse(r.optString('kind'));
    if (kind == null) return null;
    return SectionItem(
      kind: kind,
      code: r.stringOr('code', ''),
      label: r.stringOr('label', r.stringOr('code', '')),
      create: r.boolOr('create', false),
      params: r.mapOr('params'),
      route: r.optString('route'),
      method: r.optString('method'),
      hint: r.optString('hint'),
      onMonth: r.boolOr('onMonth', false),
      visible: r.boolOr('visible', true),
      actions: CommandMeta.listFrom(r, 'actions'),
    );
  }

  /// Processors only: the commands of the processor as data (`run` calls
  /// its [method]).
  final List<CommandMeta> actions;

  final MenuItemKind kind;
  final String code;
  final String label;

  /// Documents only: the «+» (create) button is shown.
  final bool create;

  /// Reports only: preset parameters (`paramsPreset`, e.g. `{"side":"CUSTOMER"}`).
  final JsonMap params;

  /// Processors only: client route (`/vat?tab=registry`). Without a route
  /// the client runs the action named by [code] (a dialog such as
  /// «Перевірити собівартість»).
  final String? route;

  /// Processors only: the RPC method the processor runs (`meta.sections`).
  /// Without a [route] and a dialog of the client, the client builds the
  /// form of the processor from the method's input schema.
  final String? method;
  final String? hint;

  /// Processors only: the screen shows the working period (`onMonth`), so a
  /// target opens it on a month, which the shell then takes as the working
  /// period (`shell/month_of_address.dart`). Targets of other processors name
  /// no month.
  final bool onMonth;

  /// `false` only with «Показати всі розділи»: not used by the organization.
  final bool visible;

  /// The same item under another name in the menu.
  SectionItem withLabel(String label) => SectionItem(
    kind: kind,
    code: code,
    label: label,
    create: create,
    params: params,
    route: route,
    method: method,
    hint: hint,
    onMonth: onMonth,
    visible: visible,
    actions: actions,
  );
}

/// Group of a section page: «Документи», «Довідники», «Звіти», «Обробки»,
/// «Регламентні», «Друковані форми».
class SectionGroup {
  const SectionGroup({
    required this.code,
    required this.label,
    required this.items,
  });

  factory SectionGroup.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return SectionGroup(
      code: r.stringOr('code', ''),
      label: r.stringOr('label', ''),
      items: [for (final i in r.mapList('items')) ?SectionItem.fromJson(i)],
    );
  }

  final String code;
  final String label;
  final List<SectionItem> items;
}

/// Business section of the side navigation.
class SectionInfo {
  const SectionInfo({
    required this.code,
    required this.label,
    required this.order,
    this.icon = '',
    this.accent,
    this.help,
    this.groups = const [],
    this.visible = true,
    this.hiddenReason,
    this.workspace,
    this.annex,
  });

  factory SectionInfo.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final workspace = r.optMap('workspace');
    return SectionInfo(
      code: r.stringOr('code', ''),
      label: r.stringOr('label', r.stringOr('code', '')),
      order: r.intOr('order', 0),
      icon: r.stringOr('icon', ''),
      accent: AccountingArea.parse(r.optString('accent')),
      help: r.optString('help'),
      groups: [for (final g in r.mapList('groups')) SectionGroup.fromJson(g)],
      visible: r.boolOr('visible', true),
      hiddenReason: r.optString('hiddenHint') ?? r.optString('hiddenReason'),
      workspace: workspace == null
          ? null
          : SectionWorkspace.fromJson(workspace),
    );
  }

  final String code;
  final String label;
  final int order;

  /// Material icon name (see [sectionIcon]).
  final String icon;

  /// The accounting area of the section; `null` if this client does not know it
  /// (the menu shows the section in the neutral accent).
  final AccountingArea? accent;

  /// Id of the «Можливості програми» page of the section.
  final String? help;
  final List<SectionGroup> groups;

  /// `false` only in the «Показати всі розділи» mode: the section is not
  /// used by the organization and is shown greyed out with [hiddenReason]
  /// (`hiddenHint` of `meta.sections`).
  final bool visible;
  final String? hiddenReason;

  /// What the section offers on its workplace: the «Створити» actions and the
  /// «Потребує уваги» signals its modules declared. `null` if there are none
  /// (an older server, a section without them, a hidden section).
  final SectionWorkspace? workspace;

  /// The section shown as the second block of this one's page rather than as an
  /// entry of the menu («Довідники» in «Адміністрування»: `arrangeMenu`).
  final SectionInfo? annex;

  /// The section and its [annex].
  Iterable<SectionInfo> get parts => [this, ?annex];

  /// The items of the section without those of its [annex].
  Iterable<SectionItem> get ownItems => groups.expand((g) => g.items);

  /// Everything the section's page lists, with its [annex].
  Iterable<SectionItem> get items => parts.expand((p) => p.ownItems);

  bool containsDocument(String type) =>
      items.any((i) => i.kind == MenuItemKind.document && i.code == type);

  bool containsReport(String code) =>
      items.any((i) => i.kind == MenuItemKind.report && i.code == code);

  bool containsCatalog(String type) =>
      items.any((i) => i.kind == MenuItemKind.catalog && i.code == type);
}

// --- the workplace of a section ------------------------------------------------

/// A section's workplace (`workspace` of a section in `meta.sections`): a line
/// under the title, the «Створити» actions and the «Потребує уваги» signals,
/// each declared by the module that owns its object. The server leaves out what
/// the user may not do or see and what the organization's profile does not use.
class SectionWorkspace {
  const SectionWorkspace({
    this.summary,
    this.actions = const [],
    this.signals = const [],
  });

  factory SectionWorkspace.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return SectionWorkspace(
      summary: r.optString('summary'),
      actions: [
        for (final a in r.mapList('actions')) ?WorkspaceAction.tryParse(a),
      ]..sort((a, b) => a.order.compareTo(b.order)),
      signals: [for (final s in r.mapList('signals')) SignalInfo.fromJson(s)]
        ..sort((a, b) => a.order.compareTo(b.order)),
    );
  }

  /// What the accounting area is about, one line («Реалізація товарів і
  /// послуг, рахунки покупцям, повернення, розрахунки з покупцями»).
  final String? summary;

  /// In their order: the first five are the keys 1…5.
  final List<WorkspaceAction> actions;

  /// In their order (the server's: by urgency of the area).
  final List<SignalInfo> signals;
}

/// An action «Створити» of a section: a new document of a type, a processor
/// or a report of the module that declared it ([target]).
class WorkspaceAction {
  const WorkspaceAction({
    required this.code,
    required this.label,
    required this.target,
    this.hint,
    this.order = 0,
    this.preset = const {},
  });

  /// The action of [json]; `null` when its target names a screen this
  /// client does not know (a newer server): the action is not offered.
  static WorkspaceAction? tryParse(JsonMap json) {
    final r = JsonReader(json);
    final Target target;
    try {
      target = Target.parse(r.optMap('target'));
    } on TargetError {
      return null;
    }
    return WorkspaceAction(
      code: r.stringOr('code', ''),
      label: r.stringOr('label', r.stringOr('code', '')),
      hint: r.optString('hint'),
      order: r.intOr('order', 0),
      target: target,
      preset: r.mapOr('preset'),
    );
  }

  final String code;
  final String label;

  /// The line under the label on the card («видаткова накладна, акт»).
  final String? hint;
  final int order;
  final Target target;

  /// Header fields preset in a new document (`{"operation": "FROM_CUSTOMER"}`);
  /// empty if there are none.
  final JsonMap preset;

  /// The document type a new document of the action is of, else `null`.
  String? get documentType => switch (target) {
    NewDocumentTarget(:final type) => type,
    _ => null,
  };
}

/// A section's «Потребує уваги» signal as the menu declares it. Its name is
/// known before the signal is counted, so the tile is already in place when the
/// number arrives («…» appears only past the loading threshold).
class SignalInfo {
  const SignalInfo({
    required this.code,
    required this.label,
    this.order = 0,
    this.cost = SignalCost.light,
    this.explain,
  });

  factory SignalInfo.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return SignalInfo(
      code: r.stringOr('code', ''),
      label: r.stringOr('label', r.stringOr('code', '')),
      order: r.intOr('order', 0),
      cost: SignalCost.parse(r.optString('cost')) ?? SignalCost.light,
      explain: r.optString('explain'),
    );
  }

  final String code;
  final String label;
  final int order;
  final SignalCost cost;

  /// What the signal counts, one or two sentences and the norm («ⓘ»,
  /// Shift+F1).
  final String? explain;
}

/// A signal counted by the server (`SignalView` of `review.signal.list`): the
/// number, the sentence that explains it, where it leads.
class SignalValue {
  const SignalValue({
    required this.code,
    required this.count,
    this.label,
    this.task,
    this.text = '',
    this.severity = DiagnosticSeverity.info,
    this.target,
    this.amount,
    this.currency,
    this.date,
    this.overdue,
    this.cost = SignalCost.light,
    this.checkedAt,
  });

  factory SignalValue.fromJson(JsonMap json) {
    final r = JsonReader(json);
    Target? target;
    try {
      final t = r.optMap('target');
      target = t == null ? null : Target.parse(t);
    } on TargetError {
      // A screen this client does not know: the tile shows the number and leads
      // nowhere.
      target = null;
    }
    return SignalValue(
      code: r.stringOr('code', ''),
      label: r.optString('label'),
      task: r.optString('task'),
      count: r.intOr('count', 0),
      text: r.stringOr('text', ''),
      severity:
          DiagnosticSeverity.parse(r.optString('severity')) ??
          DiagnosticSeverity.info,
      target: target,
      amount: r.optDecimal('amount'),
      currency: r.optString('currency'),
      date: r.optString('date'),
      overdue: r.optInt('overdue'),
      cost: SignalCost.parse(r.optString('cost')) ?? SignalCost.light,
      checkedAt: r.optString('checkedAt'),
    );
  }

  final String code;

  /// The name the server sent with the number; `null` means the menu's name
  /// ([SignalInfo.label]).
  final String? label;

  /// What to do about it, with a verb first («Виплатити зарплату»): the name of
  /// its row in «Що зробити» of the desktop.
  final String? task;
  final int count;

  /// The sentence under the number, written by the server («на 184 560,00 грн,
  /// найстаріший — 12 днів»): the server knows the amounts and how the numeral
  /// agrees with the noun.
  final String text;
  final DiagnosticSeverity severity;

  /// Where clicking the tile leads; `null` if nowhere.
  final Target? target;
  final String? amount;
  final String? currency;

  /// The oldest (debts) or the nearest (deadlines) day, `YYYY-MM-DD`.
  final String? date;

  /// How many of [count] are overdue.
  final int? overdue;
  final SignalCost cost;

  /// When it was counted (RFC 3339): the heavy ones say «станом на».
  final String? checkedAt;
}

/// A section's signals counted for an organization and a period
/// (`review.signal.list`): the values, the signals that failed, each with a
/// reason for the user, and those still being counted. The heavy ones arrive in
/// a separate call after the light ones.
class SectionSignals {
  const SectionSignals({
    this.values = const {},
    this.failed = const {},
    this.counting = const {},
  });

  factory SectionSignals.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return SectionSignals(
      values: {
        for (final v in r.mapList('signals').map(SignalValue.fromJson))
          v.code: v,
      },
      failed: {
        for (final f in r.mapList('failed'))
          JsonReader(f).stringOr('code', ''): JsonReader(f)
              .stringOr('reason', 'Не вдалося порахувати'),
      },
    );
  }

  /// By the code of the signal.
  final Map<String, SignalValue> values;

  /// The code of a signal that could not be counted → the reason.
  final Map<String, String> failed;

  /// The codes of the signals being counted now; their tiles wait for the
  /// number (a number already shown stays until the new one arrives).
  final Set<String> counting;

  /// Overlays [other] on these: its signals replace those with the same codes,
  /// and a signal counted again is no longer failed or counting.
  SectionSignals merge(SectionSignals other) => SectionSignals(
    values: {
      for (final e in values.entries)
        if (!other.failed.containsKey(e.key)) e.key: e.value,
      ...other.values,
    },
    failed: {
      for (final e in failed.entries)
        if (!other.values.containsKey(e.key)) e.key: e.value,
      ...other.failed,
    },
    counting: {
      for (final c in counting)
        if (!other.values.containsKey(c) && !other.failed.containsKey(c)) c,
      ...other.counting,
    },
  );

  /// Applies over these the response [other] to a call that asked for [codes].
  /// A code in [codes] that the response does not name (the server no longer
  /// shows that signal) is no longer counting or shown.
  SectionSignals answered(Iterable<String> codes, SectionSignals other) {
    final merged = merge(other);
    bool gone(String c) =>
        codes.contains(c) &&
        !other.values.containsKey(c) &&
        !other.failed.containsKey(c);
    return SectionSignals(
      values: {
        for (final e in merged.values.entries)
          if (!gone(e.key)) e.key: e.value,
      },
      failed: merged.failed,
      counting: {
        for (final c in merged.counting)
          if (!codes.contains(c)) c,
      },
    );
  }

  /// These numbers with [codes] marked as being counted: numbers already shown
  /// for [codes] stay, their failures are cleared.
  SectionSignals countingAlso(Iterable<String> codes) => SectionSignals(
    values: values,
    failed: {
      for (final e in failed.entries)
        if (!codes.contains(e.key)) e.key: e.value,
    },
    counting: {...counting, ...codes},
  );

  /// Only the numbers of [codes] (the heavy ones kept while a refresh of
  /// the page counts them again).
  SectionSignals only(Iterable<String> codes) => SectionSignals(
    values: {
      for (final e in values.entries)
        if (codes.contains(e.key)) e.key: e.value,
    },
  );

  /// [codes] that are still being counted could not be counted: [reason].
  SectionSignals failing(Iterable<String> codes, String reason) =>
      SectionSignals(
        values: values,
        failed: {
          ...failed,
          for (final c in codes)
            if (counting.contains(c)) c: reason,
        },
        counting: {
          for (final c in counting)
            if (!codes.contains(c)) c,
        },
      );
}

/// A menu object: what a link on a section page opens (a journal, a catalog, a
/// report, a processor). A dashboard panel names the object it shows.
typedef MenuObject = ({MenuItemKind kind, String code});

/// What the signed-in user may view, as reported by the server: the menu
/// objects of every section (`meta.sections {all: true}`). The server leaves
/// out of the menu what the user cannot view (`READ` of a journal or a catalog,
/// `RUN` of a report, `VIEW` of a processor), so a missing link means the user
/// does not see the object; the client knows no permission codes. The schema
/// (`meta.documentTypes`, `meta.reports`) is the same for everyone and says
/// nothing about it.
///
/// Anything not in the menu is hidden: a dashboard panel, a favourite report,
/// the latest documents of a type. A type named in an explicit filter of
/// `doc.list` must be viewable, or the server rejects the whole call (1007), so
/// such a filter goes through [viewableDocuments].
class MenuAccess {
  MenuAccess(List<SectionInfo> sections)
    : _objects = {
        for (final s in sections)
          for (final i in s.items) (kind: i.kind, code: i.code),
      },
      _creatable = {
        for (final s in sections)
          for (final i in s.items)
            if (i.kind == MenuItemKind.document && i.create) i.code,
      },
      _applying = {
        for (final s in sections)
          if (s.visible)
            for (final i in s.items)
              if (i.visible) (kind: i.kind, code: i.code),
      };

  final Set<MenuObject> _objects;

  /// The objects that apply to the organization: visible items of visible
  /// sections in `meta.sections {org, all: true}`. The server marks the others
  /// `visible: false`.
  final Set<MenuObject> _applying;

  /// Whether [object] applies to the organization of the menu (its module
  /// and its conditions hold for the profile on today).
  bool applies(MenuObject object) => _applying.contains(object);

  /// The document types whose menu item offers «+» (the server sends
  /// `create: false` without the right to create).
  final Set<String> _creatable;

  /// Whether the user may create documents of [type].
  bool createsDocument(String type) => _creatable.contains(type);

  /// Whether the user may view [object].
  bool shows(MenuObject object) => _objects.contains(object);

  bool showsDocument(String type) =>
      shows((kind: MenuItemKind.document, code: type));

  bool showsCatalog(String type) =>
      shows((kind: MenuItemKind.catalog, code: type));

  bool showsReport(String code) =>
      shows((kind: MenuItemKind.report, code: code));

  /// The document types of [types] the user may view, in their order.
  List<String> viewableDocuments(Iterable<String> types) => [
    for (final t in types)
      if (showsDocument(t)) t,
  ];
}

/// What a section is about: its colour ([DsSections]) and its picture
/// ([sectionPicture]). By the icon the server names; a section of a module with
/// an icon of its own goes by its accounting area.
DsSectionKind sectionKind(SectionInfo s) =>
    _kinds[s.icon] ??
    switch (s.accent) {
      AccountingArea.general => DsSectionKind.desk,
      AccountingArea.money => DsSectionKind.bank,
      AccountingArea.sales => DsSectionKind.sales,
      AccountingArea.purchases => DsSectionKind.purchases,
      AccountingArea.stock => DsSectionKind.stock,
      AccountingArea.people => DsSectionKind.people,
      AccountingArea.taxes => DsSectionKind.vat,
      AccountingArea.reporting => DsSectionKind.reports,
      AccountingArea.service || null => DsSectionKind.admin,
    };

const _kinds = <String, DsSectionKind>{
  'home': DsSectionKind.desk,
  'storefront': DsSectionKind.sales,
  'point_of_sale': DsSectionKind.sales,
  'shopping_cart': DsSectionKind.purchases,
  'inventory': DsSectionKind.stock,
  'inventory_2': DsSectionKind.stock,
  'warehouse': DsSectionKind.stock,
  'factory': DsSectionKind.stock,
  'account_balance': DsSectionKind.bank,
  'domain': DsSectionKind.assets,
  'badge': DsSectionKind.people,
  'payments': DsSectionKind.payroll,
  'receipt_long': DsSectionKind.vat,
  'account_balance_wallet': DsSectionKind.localTaxes,
  'assessment': DsSectionKind.reports,
  'lock_clock': DsSectionKind.closing,
  'menu_book': DsSectionKind.admin,
  'settings': DsSectionKind.admin,
  'admin_panel_settings': DsSectionKind.admin,
};

/// The picture of a section in the menu, on its page and in the lists of
/// sections.
GlassIconData sectionPicture(SectionInfo s) => switch (s.icon) {
  // two sections of one colour are told apart by the picture
  'point_of_sale' => GlassIcons.docInvoice,
  'factory' => GlassIcons.item,
  _ => pictureOfKind(sectionKind(s)),
};

/// The picture of what a section is about.
GlassIconData pictureOfKind(DsSectionKind kind) => switch (kind) {
  DsSectionKind.desk => GlassIcons.desk,
  DsSectionKind.sales => GlassIcons.sales,
  DsSectionKind.purchases => GlassIcons.purchases,
  DsSectionKind.stock => GlassIcons.stock,
  DsSectionKind.bank => GlassIcons.bank,
  DsSectionKind.assets => GlassIcons.assets,
  DsSectionKind.people => GlassIcons.people,
  DsSectionKind.payroll => GlassIcons.payroll,
  DsSectionKind.vat => GlassIcons.vat,
  DsSectionKind.localTaxes => GlassIcons.localTaxes,
  DsSectionKind.reports => GlassIcons.reports,
  DsSectionKind.closing => GlassIcons.closing,
  DsSectionKind.admin => GlassIcons.admin,
};

/// The icon of a section by the name used in `SectionMeta.icon` (the owner of a
/// section names its icon). An unknown name is a folder.
IconData sectionIcon(SectionInfo s) => _icons[s.icon] ?? DsIcons.folder;

const _icons = <String, IconData>{
  'home': DsIcons.home,
  'storefront': DsIcons.tag,
  'shopping_cart': DsIcons.basket,
  'inventory': DsIcons.box,
  'inventory_2': DsIcons.box,
  'warehouse': DsIcons.box,
  'factory': DsIcons.factory,
  'point_of_sale': DsIcons.till,
  'account_balance': DsIcons.bank,
  'domain': DsIcons.company,
  'badge': DsIcons.badge,
  'payments': DsIcons.banknote,
  'receipt_long': DsIcons.percentDoc,
  'account_balance_wallet': DsIcons.mapPin,
  'assessment': DsIcons.chart,
  'lock_clock': DsIcons.calendarOk,
  'menu_book': DsIcons.cardIndex,
  'settings': DsIcons.settings,
  'admin_panel_settings': DsIcons.settings,
  'folder': DsIcons.folder,
};
