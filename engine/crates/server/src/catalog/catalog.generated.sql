-- The generated migrations of the catalog: the simple
-- changes of its schema after its snapshot catalog.txt, each under `-- migration <id>`, written
-- once by `SCHEMA_UPDATE=1 cargo test -p edition-community --test product -- schema::` from the
-- difference of the declarations from the schema before it (`store::schema::changes`). Not edited
-- by hand.
-- migration catalog_004_jobs
CREATE TABLE sys_server_jobs (
    base_id TEXT NOT NULL,
    job_id TEXT NOT NULL,
    state TEXT NOT NULL,
    PRIMARY KEY (base_id, job_id)
);
