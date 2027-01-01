-- Estudo v1, SQLite 3.37+. Rode em banco VAZIO. Não aplicar ao banco do Agent Vision.
-- Três grupos lógicos reunidos para estudo. Sem FK de uma máquina para outra.
PRAGMA foreign_keys = ON;
BEGIN;
-- Destino. Em produção, integrar task_ref ao armazenamento nativo.
CREATE TABLE identity_local (
 singleton INTEGER PRIMARY KEY CHECK(singleton=1), daemon_id TEXT NOT NULL UNIQUE,
 generation TEXT NOT NULL
) STRICT;
CREATE TABLE peer (
 peer_id TEXT PRIMARY KEY, key_fingerprint TEXT NOT NULL UNIQUE,
 expires_at TEXT NOT NULL, revoked_at TEXT
) STRICT;
CREATE TABLE binding (
 binding_id TEXT PRIMARY KEY, project_id TEXT NOT NULL,
 local_root TEXT NOT NULL, repo_identity TEXT NOT NULL,
 UNIQUE(project_id,local_root)
) STRICT;
CREATE TABLE grant_local (
 peer_id TEXT REFERENCES peer, binding_id TEXT REFERENCES binding,
 policy_rev INTEGER NOT NULL CHECK(policy_rev>0),
 can_send INTEGER NOT NULL CHECK(can_send IN (0,1)),
 can_full INTEGER NOT NULL CHECK(can_full IN (0,1) AND can_full<=can_send),
 can_cancel INTEGER NOT NULL CHECK(can_cancel IN (0,1)),
 can_events INTEGER NOT NULL CHECK(can_events IN (0,1)),
 PRIMARY KEY(peer_id,binding_id)
) STRICT;
CREATE TABLE task_ref (
 task_id TEXT PRIMARY KEY, binding_id TEXT NOT NULL REFERENCES binding,
 revision INTEGER NOT NULL CHECK(revision>0), state TEXT NOT NULL,
 UNIQUE(task_id,binding_id)
) STRICT;
-- Conservar o registro ao remover a task_ref. Substituir task_id por NULL
-- e preencher deleted_at na mesma transação, antes de excluir a tarefa.
CREATE TABLE request (
 peer_id TEXT NOT NULL, client_ref TEXT NOT NULL CHECK(length(client_ref) BETWEEN 1 AND 128
 AND client_ref NOT GLOB '*[^A-Za-z0-9._:-]*'),
 binding_id TEXT NOT NULL, digest TEXT NOT NULL, task_id TEXT UNIQUE, deleted_at TEXT,
 PRIMARY KEY(peer_id,client_ref),
 FOREIGN KEY(peer_id,binding_id) REFERENCES grant_local(peer_id,binding_id),
 FOREIGN KEY(task_id,binding_id) REFERENCES task_ref(task_id,binding_id),
 CHECK((task_id IS NULL) = (deleted_at IS NOT NULL))
) STRICT;
CREATE TABLE audit_local (
 seq INTEGER PRIMARY KEY, at_utc TEXT NOT NULL, peer_id TEXT,
 operation TEXT NOT NULL, decision TEXT NOT NULL, object_id TEXT, revision INTEGER
) STRICT;
-- Painel ou coordenador emissor. A ordem local do feed não atravessa origens.
CREATE TABLE endpoint (
 daemon_id TEXT PRIMARY KEY, generation TEXT NOT NULL, label TEXT NOT NULL,
 fingerprint TEXT NOT NULL, vault_handle TEXT NOT NULL,
 UNIQUE(daemon_id,generation)
) STRICT;
CREATE TABLE checkpoint (
 daemon_id TEXT NOT NULL, generation TEXT NOT NULL, grant_rev INTEGER NOT NULL,
 cursor TEXT NOT NULL, seen_at TEXT NOT NULL, PRIMARY KEY(daemon_id,generation,grant_rev),
 FOREIGN KEY(daemon_id,generation) REFERENCES endpoint(daemon_id,generation)
) STRICT;
-- Destinos históricos permanecem na outbox mesmo após troca de geração.
CREATE TABLE outbox (
 intent_id TEXT PRIMARY KEY, daemon_id TEXT NOT NULL, generation TEXT NOT NULL,
 peer_id TEXT NOT NULL, client_ref TEXT NOT NULL, digest TEXT NOT NULL,
 sealed_body BLOB, task_id TEXT, state TEXT NOT NULL
 CHECK(state IN ('pending','unknown','accepted','held','rejected')),
 CHECK(state<>'accepted' OR task_id IS NOT NULL),
 UNIQUE(daemon_id,generation,peer_id,client_ref)
) STRICT;
-- Coordenador de plano. Uma linha de step por etapa lógica.
CREATE TABLE plan (
 plan_id TEXT PRIMARY KEY, revision INTEGER NOT NULL CHECK(revision>0), state TEXT NOT NULL
) STRICT;
CREATE TABLE step (
 plan_id TEXT REFERENCES plan, step_id TEXT, state TEXT NOT NULL,
 revision INTEGER NOT NULL CHECK(revision>0), PRIMARY KEY(plan_id,step_id)
) STRICT;
CREATE TABLE attempt (
 plan_id TEXT, step_id TEXT, number INTEGER CHECK(number>0),
 intent_id TEXT NOT NULL UNIQUE REFERENCES outbox, result_sha TEXT, approved_at TEXT,
 PRIMARY KEY(plan_id,step_id,number), FOREIGN KEY(plan_id,step_id) REFERENCES step
) STRICT;
CREATE TABLE dependency (
 plan_id TEXT, step_id TEXT, needs TEXT, CHECK(step_id<>needs),
 PRIMARY KEY(plan_id,step_id,needs),
 FOREIGN KEY(plan_id,step_id) REFERENCES step, FOREIGN KEY(plan_id,needs) REFERENCES step
) STRICT;
CREATE INDEX successor ON dependency(plan_id,needs);
CREATE INDEX to_dispatch ON outbox(state,daemon_id);
COMMIT;
-- O coordenador valida ciclos transitivos antes de ativar o plano.
-- Para reservar: BEGIN IMMEDIATE, UPDATE step SET state='reserved',revision=revision+1
-- WHERE plan_id=? AND step_id=? AND state='ready' AND revision=?.
-- Só se changes()=1, inserir outbox e attempt, COMMIT. Em conflito, ROLLBACK.
