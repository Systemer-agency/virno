part of 'setup_wizard_page.dart';

/// The editors that the module parts draw their fields with
/// ([SetupPartContext]): those of the core steps.
extension _WizardPartContext on _SetupWizardPageState {
  SetupPartContext get _partContext => _PartContext(this);
}

final class _PartContext implements SetupPartContext {
  _PartContext(this._page);

  final _SetupWizardPageState _page;

  @override
  BuildContext get context => _page.context;

  @override
  WidgetRef get ref => _page.ref;

  @override
  SetupDraft get draft => _page.d;

  @override
  Widget form(List<FieldMeta> fields, {Map<String, String?> live = const {}}) =>
      _page._form(fields, live: live);

  @override
  Widget note(String text) => _page._note(text);

  @override
  Widget fields(List<Widget> children) => _page._fields(children);

  @override
  Widget amount(
    String path,
    String label, {
    double width = 300,
    String? hint,
  }) => _page._amountText(path, label, width: width, hint: hint);

  @override
  Widget rows(
    BalanceTab tab,
    List<Widget> Function(JsonMap row) cells,
    JsonMap Function() init, {
    String? note,
  }) => _page._rowsEditor(tab, cells, init, note: note);

  @override
  Widget rowText(
    String path,
    JsonMap row,
    String field,
    String label,
    double width, {
    bool amount = false,
  }) => _page._rowText(path, row, field, label, width, amount: amount);

  @override
  Widget rowDate(
    String path,
    JsonMap row,
    String field,
    String label,
    double width,
  ) => _page._rowDate(path, row, field, label, width);

  @override
  List<BalanceTab> get balanceTabs => _page._balanceTabs;
}
