//! Change log groups (`pri_core_audit_operations.kind`) for the method namespaces owned by the
//! accounting core and the server: data the platform applies when neither a platform namespace nor
//! the method's verb determines the group (the core's `audit_kinds` hook). The verbs `import`,
//! `export`, `submit`, `approve`, `close`, `reopen` need no row. A module's use case names its own
//! group with `Command::AUDIT_KIND` (`statements.category.set`, `vat.erpn.record`,
//! `regforms.submission.setStatus`): the core names no module namespace here
//! (`cargo xtask check-deps coupling`, the kind `prefix`).

use crate::audit::AuditKind;

/// `(method prefix, group)`: the longest prefix of a method wins.
pub const METHOD_KINDS: &[(&str, AuditKind)] = &[
    // closing.month.preview, closing.impact.start (the closing itself is grouped by its verb)
    ("closing.", AuditKind::Closing),
    // the server level
    ("infobase.", AuditKind::Base),
    ("server.shutdown", AuditKind::Base),
];

/// The change log groups of the core's table: the core writes them itself; a module's use case
/// names its own group with `AUDIT_KIND`.
pub(crate) fn register(app: &mut crate::app::CoreBuilder<'_>) {
    app.app().hooks.audit_kinds.extend(
        METHOD_KINDS
            .iter()
            .map(|(prefix, kind)| ((*prefix).to_string(), *kind)),
    );
}

#[cfg(test)]
mod tests {
    use crate::audit::AuditKind;
    use crate::testing::TestApp;

    #[test]
    fn methods_fall_into_groups() {
        let t = TestApp::new();
        let kind = |m: &str| t.app.audit_kind_of(m);
        assert_eq!(kind("doc.save"), AuditKind::Document);
        assert_eq!(kind("closing.month.close"), AuditKind::Closing);
        assert_eq!(kind("norms.series.import"), AuditKind::Settings);
        assert_eq!(kind("closing.month.preview"), AuditKind::Closing);
        assert_eq!(kind("statements.comparatives.import"), AuditKind::Import);
        assert_eq!(kind("cash.bankStatement.import"), AuditKind::Import);
        assert_eq!(kind("vat.x.import"), AuditKind::Import);
        // The namespace of a module tells no group: its use case names one (`AUDIT_KIND`).
        assert_eq!(kind("statements.category.set"), AuditKind::Other);
        assert_eq!(kind("vat.erpn.registerByBuyer"), AuditKind::Other);
        assert_eq!(kind("regforms.submission.setStatus"), AuditKind::Other);
        assert_eq!(kind("user.create"), AuditKind::Users);
        assert_eq!(kind("server.shutdown"), AuditKind::Base);
        assert_eq!(kind("server.network.set"), AuditKind::Other);
        assert_eq!(kind("org.diiaCityStatus.set"), AuditKind::Other);
        assert_eq!(kind("payroll.calculate"), AuditKind::Other);
    }
}
