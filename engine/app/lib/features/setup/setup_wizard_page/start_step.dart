part of 'setup_wizard_page.dart';

/// Step «Дата початку обліку».
extension _StartStep on _SetupWizardPageState {
  /// The month is a form field (`field:start.date`): it is typed as `10.2026`
  /// or `10`, and F4 opens the choice of a month, as «За місяць» of a document
  /// does, so the month need not be picked in a dialog. The draft keeps the
  /// first day of the month (`start.date`).
  Widget _startStep() {
    final p = d.startPeriod;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        FormBuilder(
          fields: const [
            FieldMeta(
              name: 'start.date',
              label: 'Місяць початку обліку',
              kind: FieldKind.period,
              required: true,
            ),
          ],
          values: {'start.date': p?.toString()},
          errors: ValidationErrors([
            if (_fieldErrors['start.date'] case final m?)
              ValidationError(message: m, path: const ['start.date']),
          ]),
          onChanged: (name, value, {repr, required commit}) {
            d.set('start.date', Period.tryParse(value?.toString())?.fromIso);
            _changed(name);
          },
        ),
        if (p != null) ...[
          const SizedBox(height: 8),
          withSemanticsId(
            'status:setup-start',
            Text(
              'Облік починається з ${Fmt.date(p.fromIso)}. Залишки вводяться '
              'документом «Введення залишків» на ${Fmt.date(d.balancesDate)} '
              '— останній день попереднього місяця.',
            ),
          ),
          _form([
            setupFlagField(
              'start.setLockDate',
              'Встановити дату заборони змін на ${Fmt.date(d.balancesDate)}',
              hint:
                  'Після введення залишків їх не можна буде випадково змінити.',
            ),
          ]),
          _note('Робочий період бази стане ${p.label.toLowerCase()}.'),
        ],
      ],
    );
  }
}
