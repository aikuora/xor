//! The apps a project trusts, added and removed as a project admin's acts after signing in again:
//! an app is shown its secret once and keeps only its SHA-256, one project only lists an issuer's
//! app, and removing it stops every token traded through it, also once it is added again. A
//! removal is judged wholly before or after each exchange, each token's check, and each call of an
//! end user's route, which checks its token in the work it changes things in.

use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::{Value, json};

use crate::database::testing::{sha256, until, until_one_waits, until_waiting_for_rows};
use crate::database::{StoreError, Work};
use crate::ids::ProjectId;
use crate::platform::testing::ORIGIN;
use crate::tenancy::{self, PgTenancy};

use super::super::adapters::jwt::ProviderTokens;
use super::super::application::{Issuing, TokenPorts, end_user, exchange};
use super::super::domain::{AppCredentials, TokenLifetime};
use super::super::ports::{AppFound, Apps};
use super::exchange::{APP, END_USER, basic, trading, trading_fields};
use super::governed::{ADMIN, governed};
use super::{CLIENT, ISSUER, OTHER_ISSUER, Platformed, platformed};

const APPS: &str = "/v1/projects/{project_id}/apps";

/// The act of `kind` about the app `client_id` at `issuer`.
fn app_act(kind: &str, (issuer, client_id): (&str, &str)) -> Value {
    json!({"kind": kind, "app": {"issuer": issuer, "client_id": client_id}})
}

impl Platformed {
    /// Adds `APP` at `ISSUER` as `governing`, signing in again for it: its secret, which every
    /// exchange of the harness uses from now on.
    async fn add_notes_app(&self, governing: &str) -> String {
        let added = self
            .act(governing, &app_act("add_app", (ISSUER, APP)), |_| json!({}))
            .await;
        assert_eq!(
            added.status,
            200,
            "{}",
            String::from_utf8_lossy(&added.body)
        );
        let secret = added.json()["secret"].as_str().unwrap().to_owned();
        *self.app.lock().unwrap() = Some(secret.clone());
        secret
    }

    /// Removes `APP` at `ISSUER` as `governing`, signing in again for it.
    async fn remove_notes_app(&self, governing: &str) {
        let removed = self
            .act(governing, &app_act("remove_app", (ISSUER, APP)), |_| {
                json!({})
            })
            .await;
        assert_eq!(removed.status, 200);
    }

    /// The status the act of `kind` about `app` ends with, asked and performed with `token` after
    /// signing in again.
    async fn app_act_status(&self, token: &str, kind: &str, app: (&str, &str)) -> u16 {
        self.act(token, &app_act(kind, app), |_| json!({}))
            .await
            .status
    }

    /// How many rows hold `text` anywhere, of the tables an act, its sign-in, its record or an
    /// app's adding writes.
    async fn holding(&self, text: &str) -> i64 {
        sqlx::query_scalar(
            "SELECT (SELECT count(*) FROM app_client WHERE strpos(row_to_json(app_client)::text, $1) > 0)
                  + (SELECT count(*) FROM act WHERE strpos(row_to_json(act)::text, $1) > 0)
                  + (SELECT count(*) FROM record_entry
                     WHERE strpos(row_to_json(record_entry)::text, $1) > 0)
                  + (SELECT count(*) FROM sign_in WHERE strpos(row_to_json(sign_in)::text, $1) > 0)
                  + (SELECT count(*) FROM governance_token
                     WHERE strpos(row_to_json(governance_token)::text, $1) > 0)",
        )
        .bind(text)
        .fetch_one(&self.database.admin)
        .await
        .unwrap()
    }
}

#[tokio::test]
async fn an_app_is_added_after_signing_in_again_shown_its_secret_once_and_recorded_with_its_person_in_postgres()
 {
    let platform = platformed().await;
    let governing = platform.admin(ADMIN).await;
    let secret = platform.add_notes_app(&governing).await;
    let admin = platform.person_id(ADMIN).await;
    let kept: (String, String) = sqlx::query_as(
        "SELECT encode(secret_hash, 'hex'), added_by::text FROM app_client WHERE client_id = $1",
    )
    .bind(APP)
    .fetch_one(&platform.database.admin)
    .await
    .unwrap();
    assert_eq!(
        kept,
        (
            sha256(&platform.database.admin, secret.as_bytes()).await,
            admin.clone()
        )
    );
    assert_eq!(
        platform.holding(&secret).await,
        0,
        "a row keeps the app's secret"
    );
    let listed = platform.read(&governing, APPS, &[&platform.project]).await;
    assert_eq!(listed.status, 200);
    let issuers = listed.json()["issuers"].clone();
    assert_eq!(issuers[0]["issuer"], ISSUER);
    let app = &issuers[0]["apps"][0];
    assert_eq!(
        (&app["client_id"], &app["added_by"]),
        (&json!(APP), &json!(admin))
    );
    let added = platform.entries("app.added").await;
    assert_eq!(added, [(None, Some(admin.clone()), None)]);
    let token = platform.fresh_token(END_USER).await;
    assert!(platform.counts(&token).await);
    platform.remove_notes_app(&governing).await;
    assert_eq!(
        platform.entries("app.removed").await,
        [(None, Some(admin), None)]
    );
    let emptied = platform.read(&governing, APPS, &[&platform.project]).await;
    assert_eq!(emptied.json()["issuers"][0]["apps"], json!([]));
}

#[tokio::test]
async fn adding_or_removing_an_app_without_signing_in_again_is_refused_in_postgres() {
    let platform = platformed().await;
    let governing = platform.admin(ADMIN).await;
    let asked = platform
        .ask(&governing, &app_act("add_app", (ISSUER, APP)))
        .await;
    assert_eq!(asked.status, 201);
    let act = asked.json()["id"].as_str().unwrap().to_owned();
    assert_eq!(
        platform.perform(&governing, &act, &json!({})).await.status,
        403
    );
    let listed: i64 = sqlx::query_scalar("SELECT count(*) FROM app_client")
        .fetch_one(&platform.database.admin)
        .await
        .unwrap();
    assert_eq!(listed, 0);
    platform.add_notes_app(&governing).await;
    let asked = platform
        .ask(&governing, &app_act("remove_app", (ISSUER, APP)))
        .await;
    let act = asked.json()["id"].as_str().unwrap().to_owned();
    assert_eq!(
        platform.perform(&governing, &act, &json!({})).await.status,
        403
    );
    assert!(platform.counts(&platform.fresh_token(END_USER).await).await);
    assert_eq!(platform.entries("app.removed").await.len(), 0);
}

#[tokio::test]
async fn an_app_another_project_lists_at_that_issuer_or_the_platform_client_cannot_be_added_in_postgres()
 {
    let platform = platformed().await;
    let governing = platform.admin(ADMIN).await;
    let (other, _) = super::project(&platform.router, &platform.operator, "other-notes").await;
    platform.listed_in(&other, (ISSUER, "other-web")).await;
    let add = |app| platform.app_act_status(&governing, "add_app", app);
    assert_eq!(add((ISSUER, "other-web")).await, 409);
    assert_eq!(add((ISSUER, CLIENT)).await, 409);
    assert_eq!(add(("https://accounts.untrusted.example", APP)).await, 404);
    assert_eq!(add((ISSUER, APP)).await, 200);
    assert_eq!(add((ISSUER, APP)).await, 409);
    assert_eq!(add((OTHER_ISSUER, APP)).await, 200);
    let remove = |app| platform.app_act_status(&governing, "remove_app", app);
    assert_eq!(remove((ISSUER, "other-web")).await, 404);
    let spaced = platform
        .ask(&governing, &app_act("add_app", (ISSUER, "notes web")))
        .await;
    assert_eq!(spaced.status, 400);
    let owners: Vec<String> =
        sqlx::query_scalar("SELECT project_id::text FROM app_client WHERE client_id = 'other-web'")
            .fetch_all(&platform.database.admin)
            .await
            .unwrap();
    assert_eq!(owners, [other]);
}

#[tokio::test]
async fn a_platform_token_traded_through_a_removed_app_is_refused_also_once_it_is_added_again_in_postgres()
 {
    let platform = platformed().await;
    let governing = platform.admin(ADMIN).await;
    let first = platform.add_notes_app(&governing).await;
    let token = platform.fresh_token(END_USER).await;
    let id_token = platform.key.sign(&platform.id_claims(END_USER).await);
    assert!(platform.counts(&token).await);
    platform.remove_notes_app(&governing).await;
    assert!(!platform.counts(&token).await);
    let gone = platform
        .exchange_in(
            &platform.project,
            Some(basic(APP, &first)),
            trading(&id_token),
        )
        .await;
    assert_eq!(
        (gone.status, gone.json()["error"].clone()),
        (401, json!("invalid_client"))
    );
    let second = platform.add_notes_app(&governing).await;
    assert_ne!(first, second);
    assert!(
        !platform.counts(&token).await,
        "adding the app again revived a token"
    );
    let old = platform
        .exchange_in(
            &platform.project,
            Some(basic(APP, &first)),
            trading(&id_token),
        )
        .await;
    assert_eq!(old.status, 401);
    let fresh = platform.fresh_token(END_USER).await;
    assert!(platform.counts(&fresh).await);
}

/// `PgTenancy`'s apps, pausing once a work holds the app until the test lets it go on.
struct Paused<'a> {
    apps: &'a PgTenancy,
    held: &'a AtomicBool,
    released: &'a AtomicBool,
}

impl Paused<'_> {
    async fn pause(&self) {
        self.held.store(true, Ordering::SeqCst);
        until(|| self.released.load(Ordering::SeqCst)).await;
    }
}

impl Apps for Paused<'_> {
    async fn hold(
        &self,
        work: &mut Work,
        project: &ProjectId,
        client_id: &str,
    ) -> Result<(), StoreError> {
        self.apps.hold(work, project, client_id).await
    }

    async fn authenticated(
        &self,
        work: &mut Work,
        project: &ProjectId,
        presented: (&str, &str),
    ) -> Result<Option<AppFound>, StoreError> {
        let found = self.apps.authenticated(work, project, presented).await?;
        self.pause().await;
        Ok(found)
    }

    async fn added(
        &self,
        work: &mut Work,
        project: &ProjectId,
        app: (&str, &str),
    ) -> Result<Option<i64>, StoreError> {
        let added = self.apps.added(work, project, app).await?;
        self.pause().await;
        Ok(added)
    }
}

/// A removal of `APP` asked for and signed in again for by `governing`, to perform: its act.
async fn removal_asked(platform: &Platformed, governing: &str) -> String {
    let asked = platform
        .ask(governing, &app_act("remove_app", (ISSUER, APP)))
        .await;
    platform.reauthenticate(&asked, ADMIN).await;
    asked.json()["id"].as_str().unwrap().to_owned()
}

/// Performs `act` as `governing` once `held` holds, letting the paused work go on only once the
/// removal waits for it: whether it waited, and the removal's status.
async fn removed_while_held(
    platform: &Platformed,
    (governing, act): (&str, &str),
    (held, released): (&AtomicBool, &AtomicBool),
) -> (bool, u16) {
    let removed = AtomicBool::new(false);
    let removing = async {
        until(|| held.load(Ordering::SeqCst)).await;
        let answer = platform.perform(governing, act, &json!({})).await;
        removed.store(true, Ordering::SeqCst);
        answer.status
    };
    let releasing = async {
        until(|| held.load(Ordering::SeqCst)).await;
        until_one_waits(&platform.database, || removed.load(Ordering::SeqCst)).await;
        let waited = !removed.load(Ordering::SeqCst);
        released.store(true, Ordering::SeqCst);
        waited
    };
    let (status, waited) = tokio::join!(removing, releasing);
    (waited, status)
}

pub(super) fn issuing() -> Issuing<'static> {
    Issuing {
        origin: ORIGIN,
        lifetime: TokenLifetime::default(),
    }
}

#[tokio::test]
async fn an_exchange_under_way_when_its_app_is_removed_is_judged_wholly_before_the_removal_in_postgres()
 {
    let platform = platformed().await;
    let governing = platform.admin(ADMIN).await;
    let secret = platform.add_notes_app(&governing).await;
    let act = removal_asked(&platform, &governing).await;
    let (held, released) = (AtomicBool::new(false), AtomicBool::new(false));
    let paused = Paused {
        apps: &platform.platform.tenancy,
        held: &held,
        released: &released,
    };
    let ports = TokenPorts {
        store: &platform.platform.identity,
        providers: &platform.platform.egress,
        id_tokens: &ProviderTokens,
        signer: &platform.platform.signing.keys,
        apps: &paused,
    };
    let project = ProjectId::parse(&platform.project).unwrap();
    let id_token = platform.key.sign(&platform.id_claims(END_USER).await);
    let fields = trading_fields(&id_token);
    let app = AppCredentials::from_basic(&basic(APP, &secret));
    let exchanging = exchange(&ports, issuing(), &project, (app, &fields));
    let removing = removed_while_held(&platform, (&governing, &act), (&held, &released));
    let (exchanged, (waited, removal)) = tokio::join!(exchanging, removing);
    assert!(
        waited,
        "the removal did not wait for the exchange under way"
    );
    assert_eq!(removal, 200);
    let issued = exchanged.unwrap();
    assert!(!platform.counts(&issued.token).await);
}

#[tokio::test]
async fn a_tokens_check_under_way_when_its_app_is_removed_is_judged_wholly_before_the_removal_in_postgres()
 {
    let platform = platformed().await;
    let governing = platform.admin(ADMIN).await;
    platform.add_notes_app(&governing).await;
    let token = platform.fresh_token(END_USER).await;
    let act = removal_asked(&platform, &governing).await;
    let (held, released) = (AtomicBool::new(false), AtomicBool::new(false));
    let paused = Paused {
        apps: &platform.platform.tenancy,
        held: &held,
        released: &released,
    };
    let project = ProjectId::parse(&platform.project).unwrap();
    let keys = &platform.platform.signing.keys;
    let user = end_user(keys, issuing(), &project, Some(&token)).unwrap();
    let checking = async {
        let mut work = Work::begin(&platform.database.app, &project).await.unwrap();
        let ports = (&platform.platform.identity, &paused);
        let counted = user.counts(ports, &mut work).await.unwrap();
        work.commit().await.unwrap();
        counted
    };
    let removing = removed_while_held(&platform, (&governing, &act), (&held, &released));
    let (checked, (waited, removal)) = tokio::join!(checking, removing);
    assert!(waited, "the removal did not wait for the check under way");
    assert_eq!(removal, 200);
    assert!(checked.is_some(), "the check was not judged before");
    assert!(!platform.counts(&token).await);
}

#[tokio::test]
async fn a_tool_call_under_way_when_its_app_is_removed_is_judged_wholly_before_the_removal_in_postgres()
 {
    let (platform, governing) = governed().await;
    platform.add_notes_app(&governing).await;
    let token = platform.fresh_token(END_USER).await;
    let act = removal_asked(&platform, &governing).await;
    // The run's version is held, so the call waits as it stores its run, past its token's check.
    let mut held = platform.database.admin.begin().await.unwrap();
    sqlx::query("SELECT 1 FROM version FOR UPDATE")
        .execute(&mut *held)
        .await
        .unwrap();
    let (called, removed) = (AtomicBool::new(false), AtomicBool::new(false));
    let calling = async {
        let answer = platform.tool_call_as(&token, "add_note").await;
        called.store(true, Ordering::SeqCst);
        answer
    };
    let removing = async {
        until_waiting_for_rows(&platform.database, 1, || called.load(Ordering::SeqCst)).await;
        let answer = platform.perform(&governing, &act, &json!({})).await;
        removed.store(true, Ordering::SeqCst);
        answer.status
    };
    let releasing = async {
        until_waiting_for_rows(&platform.database, 1, || called.load(Ordering::SeqCst)).await;
        until_one_waits(&platform.database, || removed.load(Ordering::SeqCst)).await;
        let waited = !removed.load(Ordering::SeqCst);
        held.rollback().await.unwrap();
        waited
    };
    let (answer, removal, waited) = tokio::join!(calling, removing, releasing);
    assert!(
        waited,
        "the removal did not wait for the tool call under way"
    );
    assert_eq!(answer.status, 202, "{:?}", answer.json());
    assert_eq!(removal, 200);
    assert_eq!(platform.rows("run").await, 1);
    assert!(!platform.counts(&token).await);
}

/// The removal of `APP` under way in its own work, holding the app alone with its row deleted,
/// committed once a work waits for it or `asked` ends: whether one waited, and what `asked` ended
/// with.
async fn asked_while_removed<T>(
    platform: &Platformed,
    asked: impl Future<Output = T>,
) -> (bool, T) {
    let project = ProjectId::parse(&platform.project).unwrap();
    let mut work = Work::begin(&platform.database.app, &project).await.unwrap();
    let tenancy = &platform.platform.tenancy;
    let removed = tenancy::remove_app(tenancy, &mut work, &project, (ISSUER, APP)).await;
    assert!(removed.unwrap());
    let answered = AtomicBool::new(false);
    let asking = async {
        let answer = asked.await;
        answered.store(true, Ordering::SeqCst);
        answer
    };
    let committing = async {
        until_one_waits(&platform.database, || answered.load(Ordering::SeqCst)).await;
        let waited = !answered.load(Ordering::SeqCst);
        work.commit().await.unwrap();
        waited
    };
    let (answer, waited) = tokio::join!(asking, committing);
    (waited, answer)
}

#[tokio::test]
async fn an_exchange_asked_while_its_app_is_removed_is_judged_wholly_after_the_removal_in_postgres()
{
    let platform = platformed().await;
    let governing = platform.admin(ADMIN).await;
    platform.add_notes_app(&governing).await;
    let id_token = platform.key.sign(&platform.id_claims(END_USER).await);
    let (waited, answer) = asked_while_removed(&platform, platform.trade(&id_token)).await;
    assert!(
        waited,
        "the exchange did not wait for the removal under way"
    );
    assert_eq!(
        (answer.status, answer.json()["error"].clone()),
        (401, json!("invalid_client"))
    );
}

#[tokio::test]
async fn a_tokens_check_asked_while_its_app_is_removed_is_judged_wholly_after_the_removal_in_postgres()
 {
    let platform = platformed().await;
    let governing = platform.admin(ADMIN).await;
    platform.add_notes_app(&governing).await;
    let token = platform.fresh_token(END_USER).await;
    let (waited, counted) = asked_while_removed(&platform, platform.counts(&token)).await;
    assert!(waited, "the check did not wait for the removal under way");
    assert!(!counted);
}

#[tokio::test]
async fn an_approval_answer_asked_while_its_app_is_removed_is_judged_wholly_after_the_removal_in_postgres()
 {
    let (platform, _) = governed().await;
    let (_, approval) = platform.waiting_run().await;
    let token = platform.end_user(END_USER).await;
    let answering = platform.approve_run_as(&token, &approval);
    let (waited, answer) = asked_while_removed(&platform, answering).await;
    assert!(waited, "the answer did not wait for the removal under way");
    assert_eq!(answer.status, 401);
    let state: String = sqlx::query_scalar("SELECT state FROM approval WHERE id = $1::uuid")
        .bind(&approval)
        .fetch_one(&platform.database.admin)
        .await
        .unwrap();
    assert_eq!(state, "pending");
}
