//! `server.referenceData.upload {file, serverPassword?}` («Завантажити з файлу» on the «Довідкові
//! дані» screen): the pack file (base64, at most 64 MiB) is checked as a pack (container,
//! signature, hashes, rows) and copied into `packs/` of the data directory, and the server store is
//! reread. Databases get the new sets at their next opening (or through
//! `server.referenceData.applyAll`).

use base64::Engine as _;
use engine::Error;

use crate::usecases::{Ctx, ServerUseCase};

engine::input! {
    pub struct ReferenceDataUploadInput {
        file: ["required", "string"],
    }
}

/// A set of the uploaded pack.
#[derive(Debug, serde::Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct UploadedSet {
    pub code: String,
    pub title: String,
    pub version: String,
    pub rows: u64,
}

/// The pack taken.
#[derive(Debug, serde::Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct UploadedPack {
    pub pack: String,
    pub title: String,
    pub version: String,
    pub checked_through: String,
    /// The signing key; absent for an unsigned pack, accepted because the server setting allows it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub signed_by: Option<String>,
    pub sets: Vec<UploadedSet>,
}

#[derive(Default)]
pub struct ReferenceDataUpload;

impl ServerUseCase for ReferenceDataUpload {
    const NAME: &'static str = "server.referenceData.upload";
    const ACCESS: crate::usecases::ServerAccess =
        crate::usecases::ServerAccess::ServerAdmin(crate::usecases::Origin::Any);
    const DESCRIPTION: &'static str = "Завантажити пакет довідкових даних з файлу";
    const AGENT: engine::usecase::AgentPolicy = engine::usecase::AgentPolicy::Never;
    const LABELS: &'static [(&'static str, &'static str)] = &[("file", "Файл пакета (base64)")];
    type Input = ReferenceDataUploadInput;
    const RECEIPT: Option<crate::usecases::ServerReceipt> =
        Some(crate::usecases::ServerReceipt::Record);
    type Output = UploadedPack;

    fn result_schema() -> Option<serde_json::Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: ReferenceDataUploadInput,
        ctx: &mut Ctx<'_>,
    ) -> Result<UploadedPack, Error> {
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(input.file.trim())
            .map_err(|_| Error::field("file", "Файл пакета має бути в base64"))?;
        let pack = crate::reference_data::upload(ctx.app(), &bytes)
            .map_err(|why| Error::field("file", format!("Пакет не прийнято: {why}")))?;
        let m = &pack.manifest;
        tracing::info!(pack = %m.pack, version = %m.version, "завантажено пакет довідкових даних");
        // Writes to the server journal, since this is a server action, not a database one.
        let sets: Vec<serde_json::Value> = m
            .sets
            .iter()
            .map(|s| serde_json::json!({"code": s.code, "version": s.version}))
            .collect();
        ctx.services().bases()?.record(
            &crate::catalog::journal::Event::of_call(
                crate::catalog::journal::Action::ReferenceDataChanged,
                ctx.caller(),
                ctx.who(),
            )
            .details(serde_json::json!({"pack": m.pack, "version": m.version, "sets": sets})),
        );
        Ok(UploadedPack {
            pack: m.pack.clone(),
            title: m.title.clone(),
            version: m.version.clone(),
            checked_through: m.checked_through.to_string(),
            signed_by: pack.signed_by.clone(),
            sets: m
                .sets
                .iter()
                .map(|s| UploadedSet {
                    code: s.code.clone(),
                    title: s.title.clone(),
                    version: s.version.clone(),
                    rows: s.rows,
                })
                .collect(),
        })
    }
}
