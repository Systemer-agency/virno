//! The names that a rule declared as data refers to: the accounts of the chart, the subconto kinds,
//! the registers with their resources and dimensions, the norms of the legislation, the document
//! and catalog types, the closing steps and the values of a document. A rule template
//! ([`super::templates`]) reports them through [`super::Invariant::declared_names`]. The accounting
//! core checks them in `App::build` against the metadata of the application
//! (`engine::accounting::invariants::declared`), so a missing name is a startup error (and fails
//! every test) instead of a rule that silently judges nothing: a template skips an account missing
//! from the chart, reads a missing resource as 0 and a missing parameter as «not defined».
//!
//! The names remain plain data (the declarations are constants of their owners); only what they
//! refer to is checked.

/// The register a rule reads, with the resources and the dimensions it names.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RegisterNames {
    pub register: &'static str,
    pub resources: Vec<&'static str>,
    pub dims: Vec<&'static str>,
}

/// Where a value of a document is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocPart {
    /// A field of the header.
    Header,
    /// A total of the document (`totals.<name>`).
    Totals,
    /// A column of a table part.
    Column(&'static str),
}

/// A value in the documents that write movements of `register` (`None`: any document).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DocValueName {
    pub register: Option<&'static str>,
    pub part: DocPart,
    pub name: &'static str,
}

/// The names a declared rule refers to. See the module documentation.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DeclaredNames {
    /// Accounts or groups of the standard chart (with the patches of the modules).
    pub accounts: Vec<&'static str>,
    /// Subconto kinds.
    pub subconto: Vec<&'static str>,
    pub registers: Vec<RegisterNames>,
    /// Norms of the legislation (`norm_defs` or a family).
    pub params: Vec<&'static str>,
    /// Document types.
    pub documents: Vec<&'static str>,
    /// Catalog types.
    pub catalogs: Vec<&'static str>,
    /// Codes of closing steps.
    pub closing_steps: Vec<&'static str>,
    /// Values of documents.
    pub document_values: Vec<DocValueName>,
    /// Values of one document type (Т6 `Covers`: the columns of a consequence's share): the field
    /// or column belongs to the type itself, not to any document of a register.
    pub type_values: Vec<(&'static str, DocPart, &'static str)>,
}

impl DeclaredNames {
    pub fn new() -> Self {
        Self::default()
    }

    /// Accounts or groups of the chart.
    pub fn accounts(mut self, accounts: &[&'static str]) -> Self {
        for a in accounts {
            if !self.accounts.contains(a) {
                self.accounts.push(a);
            }
        }
        self
    }

    /// Subconto kinds.
    pub fn subconto(mut self, kinds: &[&'static str]) -> Self {
        for k in kinds {
            if !self.subconto.contains(k) {
                self.subconto.push(k);
            }
        }
        self
    }

    /// A register with the resources and the dimensions the rule names.
    pub fn register(
        mut self,
        register: &'static str,
        resources: &[&'static str],
        dims: &[&'static str],
    ) -> Self {
        let i = match self.registers.iter().position(|r| r.register == register) {
            Some(i) => i,
            None => {
                self.registers.push(RegisterNames {
                    register,
                    ..Default::default()
                });
                self.registers.len() - 1
            }
        };
        let r = &mut self.registers[i];
        for x in resources {
            if !r.resources.contains(x) {
                r.resources.push(x);
            }
        }
        for x in dims {
            if !r.dims.contains(x) {
                r.dims.push(x);
            }
        }
        self
    }

    /// Norms of the legislation.
    pub fn norms(mut self, codes: &[&'static str]) -> Self {
        for c in codes {
            if !self.params.contains(c) {
                self.params.push(c);
            }
        }
        self
    }

    /// Document types.
    pub fn documents(mut self, types: &[&'static str]) -> Self {
        for t in types {
            if !self.documents.contains(t) {
                self.documents.push(t);
            }
        }
        self
    }

    /// A catalog type.
    pub fn catalog(mut self, catalog: &'static str) -> Self {
        if !self.catalogs.contains(&catalog) {
            self.catalogs.push(catalog);
        }
        self
    }

    /// Codes of closing steps.
    pub fn closing_steps(mut self, codes: &[&'static str]) -> Self {
        for c in codes {
            if !self.closing_steps.contains(c) {
                self.closing_steps.push(c);
            }
        }
        self
    }

    /// Names a value of the documents that write movements of `register`.
    pub fn document_value(
        mut self,
        register: Option<&'static str>,
        part: DocPart,
        name: &'static str,
    ) -> Self {
        let v = DocValueName {
            register,
            part,
            name,
        };
        if !self.document_values.contains(&v) {
            self.document_values.push(v);
        }
        self
    }

    /// Names a value of the documents of type `doc_type` (and the type itself).
    pub fn type_value(mut self, doc_type: &'static str, part: DocPart, name: &'static str) -> Self {
        self = self.documents(&[doc_type]);
        let v = (doc_type, part, name);
        if !self.type_values.contains(&v) {
            self.type_values.push(v);
        }
        self
    }

    /// Whether the rule names nothing.
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}
