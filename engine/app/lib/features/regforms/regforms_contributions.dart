import 'dart:async';

import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../../core/models/models.dart';
import '../../core/models/org_profile.dart';
import '../../core/modules/slot.dart';
import '../../core/session.dart';
import '../../core/ui/ds/ds.dart';
import '../../shell/routes.dart';
import '../documents/document_extensions.dart';
import '../documents/document_slots.dart';
import 'regforms_api.dart';
import 'regforms_filing.dart';
import 'regforms_filing_strip/regforms_filing_strip.dart';
import 'regforms_models.dart';

/// What the platform crate `regforms` adds to the slots of the generic
/// screens (`regforms_module.dart`).
final regformsContributions = <Contribution>[
  // For regulated forms made per document (a tax invoice J1201016), the menu
  // offers the XML of this very document for the DPS, once it is posted. Each
  // form says which document type it is made for (`perDocument`), so the menu
  // entry is added for every type.
  documentForm.add(DocumentExtension(menu: _xmlEntries)),
  // For a document that is a report filed with the DPS (the single tax
  // declaration), shows its filing state from the journal of submissions and
  // its «подано» mark (`extra.filing`), the same state that the grid, the
  // reporting calendar and the tax calendar of a ФОП show.
  documentForm.add(DocumentExtension(statusBanner: _filingStrip)),
];

/// The filing strip of a saved declaration (`extra.filing`).
Widget? _filingStrip(DocumentFormContext ctx) {
  final doc = ctx.doc;
  if (doc.isNew) return null;
  final f = RegDocumentFiling.ofExtra(doc.serverExtra);
  if (f == null) return null;
  return RegFilingStrip(
    key: const Key('regforms-document-filing'),
    org: doc.org,
    filing: f.report,
    document: doc.id,
    documentFiled: f.filed,
    superseded: f.superseded,
    canMark: doc.isPosted,
    onChanged: () => unawaited(ctx.editor.reload()),
  );
}

/// «XML для ДПС: <форма>» in «⋮» of the form, one per regulated form made
/// for documents of its type.
List<DocumentMenuEntry> _xmlEntries(DocumentFormContext ctx) {
  final doc = ctx.doc;
  final saved = !doc.isNew;
  return [
    for (final f in _documentForms(ctx, ctx.meta, doc.org))
      DocumentMenuEntry(
        id: 'doc-regform-${f.code}',
        icon: DsIcons.code,
        onPressed: saved && doc.isPosted
            ? () => ctx.context.go(
                AppRoutes.regformsPage(
                  form: f.code,
                  period: doc.date.substring(0, 7),
                  docId: doc.id,
                ),
              )
            : null,
        label: doc.isPosted
            ? 'XML для ДПС: ${f.code}'
            : 'XML для ДПС: ${f.code} (після проведення)',
      ),
  ];
}

/// Regulated forms made for documents of [meta]: of the payer's kind when
/// the organization of the document is known (J1201016 for a company,
/// F1201016 for a ФОП).
List<RegForm> _documentForms(
  DocumentFormContext ctx,
  DocumentTypeMeta meta,
  String org,
) {
  final ref = ctx.ref;
  final orgItem = ref
      .watch(organizationsProvider)
      .value
      ?.where((o) => o.id == org)
      .firstOrNull;
  final profile = orgItem == null ? null : OrgProfile.of(orgItem);
  return [
    for (final f in ref.watch(regFormsProvider).value ?? const <RegForm>[])
      if (f.perDocument == meta.code &&
          (profile == null || f.fitsPayerOf(profile)))
        f,
  ];
}
