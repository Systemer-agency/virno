import '../core/json.dart';

/// Route locations shared by all features. Build links with these helpers
/// instead of writing paths by hand. A module keeps its own page locations in
/// its folder (`BankRoutes`, `HrRoutes`…); `clientScreensProvider`
/// (`client_screens.dart`) lists the screens the client has.
abstract final class AppRoutes {
  static const dashboard = '/';
  static const documents = '/documents';
  static const catalogs = '/catalogs';
  static const reports = '/reports';
  static const closing = '/closing';
  static const settings = '/settings';
  static const setup = '/setup';
  static const helpRoot = '/help';
  static const accounts = '/accounts';
  static const regforms = '/regforms';

  /// A screen named as data by a link: `/open?t=<ціль>` (`Target.toParam`,
  /// `OpenTargetPage`).
  static const open = '/open';

  /// Login: outside the shell, no side menu.
  static const login = '/login';
  static const firstUser = '/login/first-user';

  /// «Адміністрування → Користувачі» (tabs `users`, `sessions`).
  static const adminUsers = '/admin/users';

  /// «Користувачі → Токени агентів».
  static const agentTokens = '$adminUsers?tab=tokens';

  /// «Адміністрування → Підключити ШІ-агента» (Ctrl+K too): «Токени
  /// агентів» with the dialog open.
  static const agentConnect = '$agentTokens&connect=1';

  /// «Адміністрування → Журнал змін».
  static const adminAudit = '/admin/audit';

  /// «Адміністрування → Ця база»: the open database (rename, copy, backups,
  /// reset, «Вийти й обрати іншу базу»). The database list, creating a
  /// database, and resetting or deleting any database are on the login screen
  /// (the program itself has no «Бази»).
  static const baseAdmin = '/admin/base';

  /// «Адміністрування → Опис API»: the overview; its other pages are under
  /// it (`features/api_docs/api_docs_routes.dart`).
  static const apiDocs = '/api-docs';

  /// «Опис API» on what a token «Лише читання» may call: the modules open
  /// with the methods that only read.
  static const apiDocsReadOnly = '$apiDocs?effect=NONE';

  /// «Адміністрування → Мережевий доступ».
  static const networkSettings = '/settings?tab=network';

  /// «Налаштування → Звіти про проблему»: the user's own GitHub tokens.
  static const bugReportSettings = '/settings?tab=bugReports';
  static const interfaceSettings = '/settings?tab=interface';

  /// «Налаштування → Період і облікова політика»: the period lock date.
  static const accountingSettings = '/settings?tab=accounting';

  /// «Облікова політика» with the keyboard focus on option [id]
  /// (`<module>.<option>`, `payroll.annualBonusAvgMethod`): where Enter on a
  /// policy clause in an explanation card leads.
  static String accountingPolicyOption(String id) =>
      _uri(settings, {'tab': 'accounting', 'option': id});

  /// «Курси валют» (the NBU rates by date, «Банк і каса → Курси валют»).
  static const exchangeRates = '/settings?tab=rates';

  /// «Курси валют» of the currency [code] (`USD`): the card of a currency
  /// opens the rates of that currency, not of the first one.
  static String exchangeRatesOf(String code) =>
      _uri(settings, {'tab': 'rates', 'currency': code});

  /// «Налаштування → Норми законодавства»: the rates and limits with
  /// the dates they are in force from.
  static const norms = '/settings?tab=norms';

  /// The pages of the norm cards: `/settings/norms/<код>`; the bare path leads
  /// to [norms].
  static const normPages = '/settings/norms';

  /// The card of norm [code] (`pdfo_rate`) on [date]: a shell page with «←»
  /// back to the list. The list opens it, and an explanation card opens the
  /// norm it used on the calculation date rather than the whole list (like
  /// [exchangeRatesOf] for a currency). The address
  /// `/settings?tab=norms&norm=<код>` also leads here.
  static String norm(String code, {String? date}) =>
      _uri('$normPages/$code', {'date': ?date});

  /// «Адміністрування → Налаштування програми»: the habits of the program
  /// with their defaults and bounds.
  static const programSettings = '/settings?tab=program';

  /// «Налаштування програми» on the setting [code]
  /// (`cash.advance_report_window_days`): the card of an explanation opens
  /// the setting a finding names.
  static String programSettingOf(String code) =>
      _uri(settings, {'tab': 'program', 'setting': code});

  /// The login screen of database [base]; after login the client returns to
  /// [from]. With [bases], the screen opens on its database list («Вийти й
  /// обрати іншу базу»).
  static String loginPage({String? base, String? from, bool bases = false}) =>
      _uri(login, {'base': ?base, 'from': ?from, if (bases) 'bases': '1'});

  /// The address that opens the login of the database called [name] in any
  /// browser: what the administrator of a server open to the internet sends to
  /// its people. [client] is the address of the program itself.
  static String loginLink(Uri client, String name) => Uri(
    scheme: client.scheme,
    host: client.host,
    port: client.hasPort ? client.port : null,
    path: client.path.isEmpty ? '/' : client.path,
    fragment: _uri(login, {'name': name}),
  ).toString();

  /// The «Перший користувач» screen of database [base].
  static String firstUserPage({required String base, String? from}) =>
      _uri(firstUser, {'base': base, 'from': ?from});

  /// «Користувачі», optionally on the tab «Хто працює».
  static String users({bool sessions = false}) =>
      _uri(adminUsers, {if (sessions) 'tab': 'sessions'});

  /// «Журнал змін» filtered by a user or an object.
  static String auditJournal({
    String? user,
    String? entity,
    String? entityId,
  }) => _uri(adminAudit, {
    'user': ?user,
    'entity': ?entity,
    'entityId': ?entityId,
  });

  /// «Регламентована звітність»: optionally the forms of one [module], with the
  /// package of [form] for [period] opened, in [state] (`new` is «звітний
  /// новий», or `clarifying`) if the form has that state.
  static String regformsPage({
    String? module,
    String? form,
    String? period,
    String? docId,
    String? state,
  }) => _uri(regforms, {
    'module': ?module,
    'form': ?form,
    'period': ?period,
    'docId': ?docId,
    'state': ?state,
  });

  /// A module processor without its own screen (its form is built from the
  /// input schema of its method).
  static String processor(String section, String code) =>
      '/processor/${Uri.encodeComponent(section)}/${Uri.encodeComponent(code)}';

  /// Page of a business section.
  static String section(String code) => '/section/${Uri.encodeComponent(code)}';

  /// «Можливості програми»: page [id] scrolled to [anchor]. [section] lets
  /// the viewer find the page of a section when [id] is unknown.
  static String help(String? id, {String? anchor, String? section}) {
    if (id == null || id.isEmpty) return helpRoot;
    // A page of the accounting rule book is a path (`book/trade/trade-1`): each
    // segment is encoded, and the slashes stay.
    final path = id.split('/').map(Uri.encodeComponent).join('/');
    return _uri('$helpRoot/$path', {'anchor': ?anchor, 'section': ?section});
  }

  /// «Можливості програми» without a known page: the viewer opens the page
  /// that has [anchor] (`doc-trade.sales_invoice`), otherwise the page of
  /// [section].
  static String helpFor({String? anchor, String? section}) =>
      _uri(helpRoot, {'anchor': ?anchor, 'section': ?section});

  /// The journal of [type], or of every type in [section] that the user may
  /// view. [status] (`draft`, `posted`), [from], [to], [postable] (`true`: only
  /// the types that are posted) and [includeDeleted] (`false`: without the
  /// documents marked for deletion) filter it for this one visit
  /// (`DocumentJournalPage.query`, not saved).
  static String documentJournal({
    String? type,
    String? section,
    String? status,
    String? from,
    String? to,
    bool? postable,
    bool? includeDeleted,
  }) => _uri(documents, {
    'type': ?type,
    'section': ?section,
    'status': ?status,
    'from': ?from,
    'to': ?to,
    'postable': ?postable?.toString(),
    'includeDeleted': ?includeDeleted?.toString(),
  });

  static String _uri(String path, Map<String, String> query) =>
      Uri(path: path, queryParameters: query.isEmpty ? null : query).toString();

  static String document(String id) => '$documents/${Uri.encodeComponent(id)}';

  /// A new (unsaved) document of [type], optionally "entered on the basis of"
  /// document [basedOn]; [draft] is a one-time key to an initial body held in
  /// client memory (`PreparedForms`, `TargetOpener.openDocument`).
  static String newDocument(String type, {String? basedOn, String? draft}) =>
      _uri('$documents/new/${Uri.encodeComponent(type)}', {
        'basedOn': ?basedOn,
        'draft': ?draft,
      });

  static String catalog(String type) =>
      '$catalogs/${Uri.encodeComponent(type)}';

  static String catalogItem(String type, String id) =>
      '${catalog(type)}/${Uri.encodeComponent(id)}';

  /// A new item of [type]; with [copyOf], a copy of that item (F9 in the list).
  /// [draft] is a one-time key to an initial body held in client memory
  /// (`TargetOpener.openCatalogItem`).
  static String newCatalogItem(
    String type, {
    String? parent,
    bool group = false,
    String? copyOf,
    String? draft,
    String? subtype,
  }) => _uri('${catalog(type)}/new', {
    'parent': ?parent,
    if (group) 'group': '1',
    'copyOf': ?copyOf,
    'draft': ?draft,
    // The type of a new item of a subtyped catalog (an object of «Проєкт»).
    'subtype': ?subtype,
  });

  /// The screen of report [code] with settings that the address cannot carry
  /// (the builder spec): [draft] is a one-time key to them in client memory
  /// (`PreparedForms`, `TargetOpener.openReport`).
  static String preparedReport(String code, String draft) =>
      _uri('$reports/${Uri.encodeComponent(code)}', {'draft': draft});

  /// Report viewer. Scalar [params] travel in the query string; with
  /// [run] the report is formed immediately.
  static String report(
    String code, {
    JsonMap params = const {},
    bool run = false,
  }) {
    final q = <String, String>{
      for (final e in params.entries)
        if (e.value != null) e.key: e.value.toString(),
      if (run) 'run': '1',
    };
    return _uri('$reports/${Uri.encodeComponent(code)}', q);
  }
}
