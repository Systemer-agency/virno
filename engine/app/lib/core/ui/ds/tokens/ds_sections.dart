import 'package:material_ui/material_ui.dart';

/// The colours of one section of the program: what its page lies on ([band]),
/// the sign and the accent on a white sheet ([dark]), the quiet ground of a mark
/// on a white sheet ([tint]), and the text that keeps its contrast on [band].
///
/// On a colour the text is always ink: [dark] is for a picture, a mark or a
/// large word on white or on [tint].
@immutable
class DsSection {
  const DsSection({
    required this.band,
    required this.dark,
    required this.tint,
    required this.muted,
    required this.error,
    required this.warning,
    required this.success,
  });

  /// The ground of the page and of the entry of the menu that opened it.
  final Color band;

  final Color dark;
  final Color tint;

  /// Text that steps back on [band], a refusal, a warning and a done work on it.
  final Color muted;
  final Color error;
  final Color warning;
  final Color success;

  static DsSection lerp(DsSection a, DsSection b, double t) => DsSection(
    band: Color.lerp(a.band, b.band, t)!,
    dark: Color.lerp(a.dark, b.dark, t)!,
    tint: Color.lerp(a.tint, b.tint, t)!,
    muted: Color.lerp(a.muted, b.muted, t)!,
    error: Color.lerp(a.error, b.error, t)!,
    warning: Color.lerp(a.warning, b.warning, t)!,
    success: Color.lerp(a.success, b.success, t)!,
  );
}

/// The colour of every section in a theme, by what the section is about
/// ([DsSectionKind]). «Біла» and «Контраст» keep one ground for all of them
/// ([DsSections.same]): they are for those whom colours disturb.
@immutable
class DsSections extends ThemeExtension<DsSections> {
  const DsSections({
    required this.desk,
    required this.sales,
    required this.purchases,
    required this.stock,
    required this.bank,
    required this.assets,
    required this.people,
    required this.payroll,
    required this.vat,
    required this.localTaxes,
    required this.reports,
    required this.closing,
    required this.admin,
  });

  /// One look for every section.
  const DsSections.same(DsSection all)
    : desk = all,
      sales = all,
      purchases = all,
      stock = all,
      bank = all,
      assets = all,
      people = all,
      payroll = all,
      vat = all,
      localTaxes = all,
      reports = all,
      closing = all,
      admin = all;

  final DsSection desk;
  final DsSection sales;
  final DsSection purchases;
  final DsSection stock;
  final DsSection bank;
  final DsSection assets;
  final DsSection people;
  final DsSection payroll;
  final DsSection vat;
  final DsSection localTaxes;
  final DsSection reports;
  final DsSection closing;
  final DsSection admin;

  DsSection of(DsSectionKind kind) => switch (kind) {
    DsSectionKind.desk => desk,
    DsSectionKind.sales => sales,
    DsSectionKind.purchases => purchases,
    DsSectionKind.stock => stock,
    DsSectionKind.bank => bank,
    DsSectionKind.assets => assets,
    DsSectionKind.people => people,
    DsSectionKind.payroll => payroll,
    DsSectionKind.vat => vat,
    DsSectionKind.localTaxes => localTaxes,
    DsSectionKind.reports => reports,
    DsSectionKind.closing => closing,
    DsSectionKind.admin => admin,
  };

  static DsSections? maybeOf(BuildContext context) =>
      Theme.of(context).extension<DsSections>();

  @override
  DsSections copyWith() => this;

  @override
  DsSections lerp(covariant DsSections? other, double t) {
    if (other == null) return this;
    DsSection at(DsSectionKind kind) =>
        DsSection.lerp(of(kind), other.of(kind), t);
    return DsSections(
      desk: at(DsSectionKind.desk),
      sales: at(DsSectionKind.sales),
      purchases: at(DsSectionKind.purchases),
      stock: at(DsSectionKind.stock),
      bank: at(DsSectionKind.bank),
      assets: at(DsSectionKind.assets),
      people: at(DsSectionKind.people),
      payroll: at(DsSectionKind.payroll),
      vat: at(DsSectionKind.vat),
      localTaxes: at(DsSectionKind.localTaxes),
      reports: at(DsSectionKind.reports),
      closing: at(DsSectionKind.closing),
      admin: at(DsSectionKind.admin),
    );
  }
}

/// What a section is about: its colour ([DsSections]) and its picture
/// (`SectionPicture`) go by it.
enum DsSectionKind {
  desk,
  sales,
  purchases,
  stock,
  bank,
  assets,
  people,
  payroll,
  vat,
  localTaxes,
  reports,
  closing,
  admin,
}
