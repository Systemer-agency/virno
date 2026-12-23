//! `infobase.demo.extend {id, stop?}` → `{seeding}`: the next steps for a demo database with
//! volume. `infobase.create {volume}` creates the database and its setup (or copies the prebuilt
//! image); the client then calls this method until `seeding.complete`, showing «березень 2025, день
//! 12 з 31 (2 з 22)».
//!
//! Seeding is a long write to the database (`engine::platform::steps`). In one short transaction
//! the call starts the database's `demo.extend` task, or finds the running one, then waits for its
//! steps at most `templates::STEP_WAIT` (10 s) and returns how far they got. The steps run on the
//! server queue, each in its own transaction, so the database's users can work between them, and
//! they continue while nobody is asking: with the window closed the database is still filled, and
//! after a server restart seeding resumes from the last committed step. `stop: true` («Зупинити»)
//! cancels the task and keeps the days already done in the database; «Дозаповнити демо-дані» in
//! «Адміністрування → Ця база» starts it again. Seeding runs up to the cutoff given at creation or,
//! without one, up to yesterday; the catalog records where it stopped (`infobase.list` →
//! `seeding`).

use engine::Error;

use crate::templates::{self, Seeding};
use crate::usecases::{Ctx, ServerUseCase};

engine::input! {
    pub struct DemoExtendInput {
        id: ["trim", "required", "string"],
        stop: [{"default": false}, "boolean"],
    }
}

#[derive(Debug, serde::Serialize, schemars::JsonSchema)]
pub struct DemoExtendOutput {
    pub seeding: Seeding,
}

#[derive(Default)]
pub struct InfobaseDemoExtend;

impl ServerUseCase for InfobaseDemoExtend {
    const NAME: &'static str = "infobase.demo.extend";
    const ACCESS: crate::usecases::ServerAccess = crate::usecases::ServerAccess::InBase(
        &engine::access::ADMIN_BASES,
        crate::usecases::Origin::Any,
    );
    const DESCRIPTION: &'static str =
        "Дозаповнює демо-базу з обсягом наступними днями (до межі або до вчора)";
    const TITLE: Option<&'static str> = Some("Заповнення демо-даних");
    const ERRORS: &'static [engine::usecase::ErrorCode] = &[engine::usecase::ErrorCode::NotFound];
    const WORKFLOW: engine::usecase::Workflow = engine::usecase::Workflow {
        requires: &["infobase.create"],
        ..engine::usecase::Workflow::NONE
    };
    const LABELS: &'static [(&'static str, &'static str)] =
        &[("id", "База"), ("stop", "Зупинити заповнення")];
    type Input = DemoExtendInput;
    const RECEIPT: Option<crate::usecases::ServerReceipt> =
        Some(crate::usecases::ServerReceipt::Record);
    type Output = DemoExtendOutput;

    fn result_schema() -> Option<serde_json::Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: DemoExtendInput,
        ctx: &mut Ctx<'_>,
    ) -> Result<DemoExtendOutput, Error> {
        let dir = ctx.services().bases()?;
        let entry = dir.entry(&input.id)?;
        ctx.require_session_in(&input.id)?;
        let Some(before) = entry.seeding.clone() else {
            return Err(Error::business(format!(
                "База «{}» створена без обсягу демо-даних: дозаповнювати нічого",
                entry.name
            )));
        };
        let actor = ctx.actor();
        let requested = before.requested.clone();
        let app = ctx.app();
        if input.stop {
            // «Зупинити»: cancel the task and keep the steps already done
            ctx.with_base(&input.id, |conn| {
                if let Some(job) = templates::running_extend(app, conn)? {
                    app.call_as(conn, &actor, "job.cancel", serde_json::json!({"id": job}))?;
                }
                Ok(())
            })?;
        } else {
            let job = ctx.with_base(&input.id, |conn| {
                templates::start_extend(app, conn, &actor, requested.as_deref())
            })?;
            let outcome = match ctx.services().job_server() {
                Some(server) => {
                    crate::steps::wait_for(&server, &input.id, job, templates::STEP_WAIT)
                }
                // A tool without the queue of the server: the steps here, to the end.
                None => Some(ctx.with_base(&input.id, |conn| {
                    Ok(engine::platform::steps::run_to_end(app, conn, &actor, &job)?.0)
                })),
            };
            // A step that failed stopped the task: the reason is the answer.
            if let Some(Err(e)) = outcome {
                return Err(e);
            }
        }
        let today = app.today();
        let seeding = ctx
            .with_base(&input.id, |conn| {
                // As with any seeding, this bypasses the change feed, so the database's cached
                // artifacts are dropped.
                app.forget_base_artifacts(conn);
                templates::seeding_of(app, conn, requested.as_deref(), today, before.image)
            })?
            .ok_or_else(|| Error::internal("демо-дані без сеансу заповнення"))?;
        dir.update(|r| {
            if let Some(e) = r.get_mut(&input.id) {
                e.seeding = Some(seeding.clone());
            }
            Ok(())
        })?;
        tracing::info!(
            base = %input.id,
            cursor = %seeding.cursor,
            complete = seeding.complete,
            "демо-дані дозаповнено"
        );
        Ok(DemoExtendOutput { seeding })
    }
}
