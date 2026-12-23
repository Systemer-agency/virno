part of 'setup_wizard_page.dart';

/// Step «План рахунків».
extension _ChartStep on _SetupWizardPageState {
  Widget _chartStep() {
    final rows = d.rows('subaccounts');
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        _note(
          'План рахунків — за наказом Мінфіну від 30.11.1999 № 291, уже '
          'заповнений. Рахунки плану не видаляються; можна додати власні '
          'субрахунки. Спрощений план для малих і мікро — у наступних '
          'версіях програми.',
        ),
        const SizedBox(height: 8),
        DsFieldRows(
          key: const Key('setup-rows-subaccounts'),
          name: 'subaccounts',
          rowCount: rows.length,
          rowKey: (i) => '${rows[i]['uid']}',
          cells: (_, i) => [
            _rowText(
              'subaccounts',
              rows[i],
              'parent',
              'Рахунок вищого рівня',
              180,
            ),
            _rowText('subaccounts', rows[i], 'code', 'Код субрахунку', 160),
            _rowText('subaccounts', rows[i], 'name', 'Назва', 360),
          ],
          onRemove: (i) => _removeRow('subaccounts', rows[i]),
          onAdd: () => _addRow('subaccounts', {}),
          addKey: const Key('setup-add-subaccount'),
          addLabel: 'Додати субрахунок',
        ),
      ],
    );
  }
}
