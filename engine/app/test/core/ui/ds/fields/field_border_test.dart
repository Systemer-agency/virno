// Tests the outline of a field: none at rest where the fill tells the field, a
// quiet line and a mark, the «риска», in a theme of lines; ink with the keyboard,
// red when it is wrong, and no mark where nothing is written.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/core/ui/ds/fields/field_border.dart';

void main() {
  const box = Rect.fromLTWH(0, 0, 200, 40);

  DsFieldBorder resolved(
    AppThemeVariant v,
    Set<WidgetState> states, {
    bool writes = true,
  }) {
    final spec = v.spec;
    final border = DsFieldStyle.borderOf(
      spec.scheme,
      spec.colors,
      spec.shape,
      writes: writes,
    ) as WidgetStateInputBorder;
    return border.resolve(states) as DsFieldBorder;
  }

  for (final v in AppThemeVariant.values) {
    test('${v.name}: the state of the field is in its mark and its line', () {
      final scheme = v.spec.scheme;
      final rest = resolved(v, {});
      final outlined = v.spec.shape.outlined;
      expect(rest.mark, outlined ? scheme.outline : isNull);
      expect(rest.focused, isFalse);
      expect(rest.borderSide.width, outlined ? DsFieldLine.rest : 0);

      final focused = resolved(v, {WidgetState.focused});
      expect(focused.focused, isTrue);
      expect(focused.borderSide.color, v.spec.colors.focusRing);
      expect(focused.mark, outlined ? focused.borderSide.color : isNull);
      expect(focused.borderSide.width, DsFieldLine.strong);

      final wrong = resolved(v, {WidgetState.error});
      expect(wrong.mark, outlined ? scheme.error : isNull);
      expect(wrong.borderSide.color, scheme.error);

      expect(resolved(v, {WidgetState.disabled}).mark, isNull);
      expect(resolved(v, {}, writes: false).mark, isNull);
      expect(resolved(v, {WidgetState.focused}, writes: false).mark, isNull);
    });
  }

  test(
    'the mark stands in the padding of the field, and is its start edge with '
    'the keyboard on it',
    () {
      const ink = Color(0xFF18201B);
      const rest = DsFieldBorder(
        borderSide: BorderSide(color: Color(0xFFCDD6BE)),
        mark: ink,
      );
      expect(
        (Canvas canvas) => rest.paint(canvas, box),
        paints
          ..rrect(
            color: ink,
            rrect: RRect.fromLTRBR(
              DsFieldMark.start,
              DsFieldMark.inset,
              DsFieldMark.start + DsFieldMark.width,
              40 - DsFieldMark.inset,
              const Radius.circular(DsFieldMark.width / 2),
            ),
          )
          ..rrect(color: const Color(0xFFCDD6BE)),
      );
      expect(
        DsFieldMark.start + DsFieldMark.width,
        lessThanOrEqualTo(DsFieldStyle.contentPadding.left),
      );
      expect(DsFieldMark.edge, lessThan(DsFieldStyle.contentPadding.left));
      expect(
        (Canvas canvas) => rest.copyWith(focused: true).paint(canvas, box),
        paints
          ..clipRRect()
          ..rect(
            color: ink,
            rect: const Rect.fromLTWH(0, 0, DsFieldMark.edge, 40),
          ),
      );
      // From right to left the mark is at the other end.
      expect(
        (Canvas canvas) =>
            rest.paint(canvas, box, textDirection: TextDirection.rtl),
        paints..rrect(
          color: ink,
          rrect: DsFieldMark.at(box, inset: DsFieldMark.inset, rtl: true),
        ),
      );
      expect(
        (Canvas canvas) => const DsFieldBorder().paint(canvas, box),
        paintsExactlyCountTimes(#drawRRect, 1),
      );
    },
  );

  test('a change of state moves from one line to the other', () {
    const a = DsFieldBorder(mark: Color(0xFF000000));
    const b = DsFieldBorder(
      borderSide: BorderSide(width: 2),
      mark: Color(0xFFFFFFFF),
      focused: true,
    );
    final half = ShapeBorder.lerp(a, b, 0.5)! as DsFieldBorder;
    expect(half.borderSide.width, 1.5);
    expect(half.mark, Color.lerp(a.mark, b.mark, 0.5));
    expect(half.focused, isTrue);
    expect(ShapeBorder.lerp(a, b, 0.2), isNot(half));
    expect(a, const DsFieldBorder(mark: Color(0xFF000000)));
    expect(a.hashCode, const DsFieldBorder(mark: Color(0xFF000000)).hashCode);
    expect(a.scale(2).mark, a.mark);
  });
}
