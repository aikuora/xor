//! Team projects: on an engine with a team issuer, a project the builder's team governs trusts that
//! issuer alone for its admins' sign-ins, and takes its admins from its role claim. Each sign-in
//! there exchanges its code with a client assertion signed with the engine's own key, which the
//! operation API answers, and keeps the person's claimed row while the claim names the project,
//! dropping it once one does not. An invitation project never takes the team issuer's claim. A
//! team project's own trusted providers are where its end users sign in, so its admins find the
//! apps added there listed, though they sign in at the team issuer.

use jsonwebtoken::jwk::{Jwk, ThumbprintHash};
use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode, decode_header};
use serde_json::{Value, json};

use crate::database::Work;
use crate::ids::{PersonId, ProjectId};
use crate::platform::testing::{TEAM_CLIENT, TEAM_ISSUER, team};
use crate::tenancy::{add_app, project_admins};

use super::clients::{CLI, STATE, VERIFIER};
use super::exchange::APP;
use super::{
    Answer, CLIENT, Call, ISSUER, Platformed, Started, platformed, platformed_with, query_value,
    session_cookie,
};

pub const MEMBER: &str = "team-member-1";
const STRANGER: &str = "team-stranger-7";
const OPERATION: &str = "external/operation.openapi.json";
const ENGINE_KEY: &str = "/v1/engine/key";
const APPS: &str = "/v1/projects/{project_id}/apps";

/// A platform on an engine whose team issuer is the tests', whose `project` is a team project the
/// operator made, and the invitation project made before it.
pub async fn teamed() -> (Platformed, String) {
    let platform = platformed_with(|mut platform| {
        platform.tenancy = platform.tenancy.with_team(Some(team()));
        platform
    })
    .await;
    let made = platform
        .make(&json!({"name": "acme-team", "team": true}))
        .await;
    assert_eq!(made.status, 201, "{}", String::from_utf8_lossy(&made.body));
    let invited = platform.project.clone();
    let project = made.json()["id"].as_str().unwrap().to_owned();
    (
        Platformed {
            project,
            ..platform
        },
        invited,
    )
}

impl Platformed {
    /// The operation API's answer to making a project of `body`, as the operator.
    pub async fn make(&self, body: &Value) -> Answer {
        let call = Call::new("POST", "/v1/projects", &[])
            .json(body)
            .with_token(&self.operator);
        self.send_to(&self.router, OPERATION, call).await
    }

    /// The claims of the team issuer's ID token for `subject`, for the sign-in that sent `nonce`,
    /// its role claim naming this project.
    pub async fn team_claims(&self, subject: &str, nonce: &str) -> Value {
        let mut claims = self.claims(TEAM_ISSUER, subject, nonce).await;
        claims["xor_project_admin"] = json!([self.project]);
        claims
    }

    /// The callback's answer once the team issuer hands out, for `started`, what `token` makes of
    /// the claims of `subject` naming this project.
    pub async fn team_returned(
        &self,
        started: Started,
        subject: &str,
        token: impl FnOnce(Value) -> String,
    ) -> Answer {
        let claims = self.team_claims(subject, &started.nonce).await;
        self.hands_out(token(claims));
        self.callback(Some(started.cookie), &started.state).await
    }

    /// A console's sign-in of `subject` at the team issuer, its ID token as `token` makes it of
    /// claims naming this project.
    pub async fn team_sign_in(&self, subject: &str, token: impl FnOnce(Value) -> String) -> Answer {
        let started = self.start(TEAM_ISSUER, None).await;
        self.team_returned(started, subject, token).await
    }

    /// The code `CLI`'s sign-in of `subject` at the team issuer came back with, its claims changed
    /// by `change`, when it came back with one.
    pub async fn team_code(
        &self,
        subject: &str,
        change: impl FnOnce(&mut Value),
    ) -> Option<String> {
        let started = self
            .client_start(CLI, &[("issuer", TEAM_ISSUER), ("login_hint", subject)])
            .await;
        assert_eq!(
            query_value(&started.url, "login_hint").as_deref(),
            Some(subject)
        );
        let back = self
            .team_returned(started, subject, |mut claims| {
                change(&mut claims);
                self.key.sign(&claims)
            })
            .await;
        assert_eq!(
            query_value(back.location(), "state").as_deref(),
            Some(STATE)
        );
        query_value(back.location(), "code")
    }

    /// A governance token of `CLI` for `subject`, whom the team issuer's claim names.
    pub async fn team_token(&self, subject: &str) -> String {
        let code = self.team_code(subject, |_| {}).await.unwrap();
        let traded = self.trade_code(CLI, &code, VERIFIER).await;
        assert_eq!(
            traded.status,
            200,
            "{}",
            String::from_utf8_lossy(&traded.body)
        );
        traded.json()["access_token"].as_str().unwrap().to_owned()
    }

    /// The project's admins as the deploy API counts them.
    pub async fn admins(&self) -> u32 {
        let project = ProjectId::parse(&self.project).unwrap();
        project_admins(&self.platform.tenancy, &project)
            .await
            .unwrap()
    }

    /// The engine's own key, as the operation API answers it to `operator`.
    async fn engine_key(&self, operator: Option<&str>) -> Answer {
        let mut call = Call::new("GET", ENGINE_KEY, &[]);
        call.bearer = operator.map(str::to_owned);
        self.send_to(&self.router, OPERATION, call).await
    }
}

/// `claims` with `claim` as its role claim, or with none.
fn claimed(claims: &mut Value, claim: Option<Value>) {
    if let Some(claim) = claim {
        claims["xor_project_admin"] = claim;
    } else {
        claims.as_object_mut().unwrap().remove("xor_project_admin");
    }
}

#[tokio::test]
async fn a_team_project_is_signed_in_to_at_the_team_issuer_alone_in_postgres() {
    let (platform, _) = teamed().await;
    let path = "/v1/projects/{project_id}/providers";
    let listed = platform
        .send(Call::new("GET", path, &[&platform.project]))
        .await;
    assert_eq!(listed.json(), json!({"issuers": [TEAM_ISSUER]}));
    let started = platform.start(TEAM_ISSUER, None).await;
    assert!(
        started
            .url
            .starts_with(&format!("{TEAM_ISSUER}/authorize?"))
    );
    assert_eq!(
        query_value(&started.url, "client_id").as_deref(),
        Some(TEAM_CLIENT)
    );
    // No other issuer, and no invitation, since a team project writes none.
    let elsewhere = platform.start_at(&platform.project, ISSUER, None).await;
    assert_eq!(elsewhere.status, 404);
    let invitation = "0f9e8d7c-6b5a-4e3d-9c2b-1a0f9e8d7c6b";
    let invited = platform
        .start_at(&platform.project, TEAM_ISSUER, Some(invitation))
        .await;
    assert_eq!(invited.status, 404);
    assert_eq!(platform.egress.0.lock().unwrap().exchanges.len(), 0);
    assert_eq!(platform.count("sign_in.refused").await, 0);
}

#[tokio::test]
async fn a_team_sign_in_exchanges_its_code_with_the_engines_client_assertion_in_postgres() {
    let (platform, _) = teamed().await;
    let answer = platform
        .team_sign_in(MEMBER, |claims| platform.key.sign(&claims))
        .await;
    assert_eq!(answer.location(), format!("/console/{}/", platform.project));
    assert!(session_cookie(&answer).is_some());
    let exchange = platform.egress.0.lock().unwrap().exchanges[0].clone();
    assert_eq!(
        (&exchange["issuer"], &exchange["client_id"]),
        (&json!(TEAM_ISSUER), &json!(TEAM_CLIENT))
    );
    let assertion = exchange["client_assertion"].as_str().unwrap();
    let answered = platform.engine_key(Some(&platform.operator)).await;
    let public: Jwk = serde_json::from_value(answered.json()).unwrap();
    let header = decode_header(assertion).unwrap();
    assert_eq!(header.alg, Algorithm::EdDSA);
    assert_eq!(header.kid, public.common.key_id);
    let mut validation = Validation::new(Algorithm::EdDSA);
    validation.set_audience(&[format!("{TEAM_ISSUER}/token")]);
    validation.set_issuer(&[TEAM_CLIENT]);
    let claims = decode::<Value>(
        assertion,
        &DecodingKey::from_jwk(&public).unwrap(),
        &validation,
    )
    .unwrap()
    .claims;
    assert_eq!(claims["sub"], TEAM_CLIENT);
    let lasts = claims["exp"].as_i64().unwrap() - claims["iat"].as_i64().unwrap();
    assert_eq!(lasts, 60);
    assert!(claims["jti"].as_str().is_some_and(|id| !id.is_empty()));
    assert_eq!(platform.count("claimed_admin").await, 1);
    assert_eq!(platform.count("project_admin").await, 0);
    assert_eq!(platform.admins().await, 1);
}

#[tokio::test]
async fn a_team_admin_trades_their_sign_ins_code_for_a_governance_token_in_postgres() {
    let (platform, _) = teamed().await;
    let token = platform.team_token(MEMBER).await;
    assert_eq!(platform.governs(&token).await, 200);
    let exchanges = platform.egress.0.lock().unwrap().exchanges.clone();
    assert!(
        exchanges
            .iter()
            .all(|asked| asked["client_assertion"].is_string())
    );
}

#[tokio::test]
async fn the_engines_own_key_is_answered_to_the_operator_alone_in_postgres() {
    let platform = platformed().await;
    let answered = platform.engine_key(Some(&platform.operator)).await;
    assert_eq!(answered.status, 200);
    let body = answered.json();
    assert!(body.get("d").is_none(), "{body}");
    let public: Jwk = serde_json::from_value(body.clone()).unwrap();
    assert_eq!(
        public.thumbprint(ThumbprintHash::SHA256).unwrap(),
        body["kid"].as_str().unwrap()
    );
    assert_eq!(
        platform.platform.engine.kid(),
        body["kid"].as_str().unwrap()
    );
    let keys = platform
        .send(Call::new("GET", "/v1/token/keys", &[]))
        .await
        .json();
    let token_kids: Vec<&Value> = keys["keys"]
        .as_array()
        .unwrap()
        .iter()
        .map(|key| &key["kid"])
        .collect();
    assert!(!token_kids.contains(&&body["kid"]), "it signs no token");
    assert_eq!(platform.engine_key(None).await.status, 401);
    let wrong = "3c9e1f70-2b4d-4e8a-a1c5-7d6f0e2b9a83";
    assert_eq!(platform.engine_key(Some(wrong)).await.status, 401);
}

#[tokio::test]
async fn a_team_token_whose_claim_names_another_project_or_made_for_another_engine_is_refused_in_postgres()
 {
    let (platform, invited) = teamed().await;
    let elsewhere = "7a1c3e5f-0000-4000-8000-0000000000ff";
    for named in [json!([invited]), json!([elsewhere])] {
        let answer = platform
            .team_sign_in(STRANGER, |mut claims| {
                claims["xor_project_admin"] = named;
                platform.key.sign(&claims)
            })
            .await;
        assert!(
            answer.location().ends_with("?refused=not-admin"),
            "{}",
            answer.location()
        );
        assert_eq!(session_cookie(&answer), None);
    }
    // Made for another engine: its audience is another engine's client id at the team issuer.
    let answer = platform
        .team_sign_in(MEMBER, |mut claims| {
            claims["aud"] = json!("xor-another-engine");
            platform.key.sign(&claims)
        })
        .await;
    assert!(
        answer.location().ends_with("?refused=provider"),
        "{}",
        answer.location()
    );
    assert_eq!(platform.count("claimed_admin").await, 0);
    assert_eq!(platform.count("person").await, 0);
    assert_eq!(platform.count("console_session").await, 0);
}

#[tokio::test]
async fn a_team_sign_in_without_the_role_claim_for_the_project_is_refused_recorded_and_limited_in_postgres()
 {
    let (platform, _) = teamed().await;
    let too_many: Vec<String> = (0..257).map(|_| platform.project.clone()).collect();
    let claims = [
        None,
        Some(json!([])),
        Some(json!(platform.project)),
        Some(json!(too_many)),
        Some(json!([7, platform.project])),
    ];
    for claim in claims {
        let answer = platform
            .team_sign_in(STRANGER, |mut claims| {
                claimed(&mut claims, claim);
                platform.key.sign(&claims)
            })
            .await;
        assert!(
            answer.location().ends_with("?refused=not-admin"),
            "{}",
            answer.location()
        );
    }
    let limited = platform
        .team_sign_in(STRANGER, |mut claims| {
            claims["xor_project_admin"] = json!([]);
            platform.key.sign(&claims)
        })
        .await;
    assert!(limited.location().ends_with("?refused=limited"));
    let recorded: Vec<(Option<String>, Option<String>)> =
        sqlx::query_as("SELECT issuer, subject FROM record_entry WHERE kind = 'sign_in.refused'")
            .fetch_all(&platform.database.admin)
            .await
            .unwrap();
    let stranger = (Some(TEAM_ISSUER.to_owned()), Some(STRANGER.to_owned()));
    assert_eq!(recorded, vec![stranger; 5]);
    assert_eq!(platform.count("person").await, 0, "no person is made");
    assert_eq!(platform.count("claimed_admin").await, 0);
    // A governance client's sign-in without it gets no code either.
    let code = platform
        .team_code("another-stranger", |claims| {
            claims["xor_project_admin"] = json!([]);
        })
        .await;
    assert_eq!(code, None);
}

#[tokio::test]
async fn the_admins_of_a_team_project_follow_the_role_claim_alone_in_postgres() {
    let (platform, invited) = teamed().await;
    let named = platform
        .team_sign_in(MEMBER, |claims| platform.key.sign(&claims))
        .await;
    let session = session_cookie(&named);
    assert_eq!(
        platform
            .session(&platform.project, session.clone())
            .await
            .status,
        200
    );
    let token = platform.team_token(MEMBER).await;
    assert_eq!(platform.admins().await, 1);
    // The claim no longer names the project: the person is no project admin from then on.
    let dropped = platform
        .team_sign_in(MEMBER, |mut claims| {
            claims["xor_project_admin"] = json!([invited]);
            platform.key.sign(&claims)
        })
        .await;
    assert!(dropped.location().ends_with("?refused=not-admin"));
    assert_eq!(platform.count("claimed_admin").await, 0);
    assert_eq!(platform.admins().await, 0);
    assert_eq!(
        platform.session(&platform.project, session).await.status,
        403
    );
    assert_eq!(platform.governs(&token).await, 403);
    // Named again, they are one again.
    let again = platform
        .team_sign_in(MEMBER, |claims| platform.key.sign(&claims))
        .await;
    assert!(session_cookie(&again).is_some());
    assert_eq!(platform.admins().await, 1);
}

#[tokio::test]
async fn an_invitation_project_takes_its_admins_from_its_invitation_even_at_the_team_issuer_in_postgres()
 {
    let (platform, invited) = teamed().await;
    // The team issuer is no provider of the invitation project.
    let refused = platform.start_at(&invited, TEAM_ISSUER, None).await;
    assert_eq!(refused.status, 404);
    // One that lists it as its own provider admits only whom its invitation names.
    let own =
        json!({"name": "acme-own", "oidc": [{"issuer": TEAM_ISSUER, "client_id": "xor-own"}]});
    let made = platform.make(&own).await.json();
    let project = made["id"].as_str().unwrap().to_owned();
    let invitation = made["invitation"].as_str().unwrap();
    let invitation = invitation.rsplit('/').next().unwrap().to_owned();
    super::stored(&platform.database, &project).await;
    let own_returned = |invitation: Option<String>| {
        let (platform, project) = (&platform, &project);
        async move {
            let answer = platform
                .start_at(project, TEAM_ISSUER, invitation.as_deref())
                .await;
            let started = super::started(&answer);
            let mut claims = platform.claims(TEAM_ISSUER, MEMBER, &started.nonce).await;
            claims["aud"] = json!("xor-own");
            claims["xor_project_admin"] = json!([project]);
            platform.hands_out(platform.key.sign(&claims));
            platform
                .callback(Some(started.cookie), &started.state)
                .await
        }
    };
    let claimed = own_returned(None).await;
    assert!(
        claimed.location().ends_with("?refused=not-admin"),
        "{}",
        claimed.location()
    );
    let redeemed = own_returned(Some(invitation)).await;
    assert_eq!(redeemed.location(), format!("/console/{project}/"));
    assert!(session_cookie(&redeemed).is_some());
    let exchanges = platform.egress.0.lock().unwrap().exchanges.clone();
    for asked in exchanges {
        assert_eq!(asked["client_id"], "xor-own");
        assert!(asked.get("client_assertion").is_none(), "{asked}");
    }
    assert_eq!(platform.count("claimed_admin").await, 0);
    assert_eq!(platform.count("project_admin").await, 1);
}

#[tokio::test]
async fn a_team_projects_apps_are_listed_at_its_own_providers_in_postgres() {
    let (teamed, _) = teamed().await;
    let own = json!({"name": "acme-apps", "team": true, "oidc": [
        {"issuer": ISSUER, "client_id": CLIENT}
    ]});
    let made = teamed.make(&own).await;
    assert_eq!(made.status, 201, "{}", String::from_utf8_lossy(&made.body));
    let platform = Platformed {
        project: made.json()["id"].as_str().unwrap().to_owned(),
        ..teamed
    };
    let token = platform.team_token(MEMBER).await;
    let admin: String = sqlx::query_scalar(
        "SELECT id::text FROM person WHERE project_id = $1::uuid AND issuer = $2 AND subject = $3",
    )
    .bind(&platform.project)
    .bind(TEAM_ISSUER)
    .bind(MEMBER)
    .fetch_one(&platform.database.admin)
    .await
    .unwrap();
    // The app is added at the project's own provider, where its end users sign in.
    let project = ProjectId::parse(&platform.project).unwrap();
    let person = PersonId::parse(&admin).unwrap();
    let mut work = Work::begin(&platform.database.app, &project).await.unwrap();
    let added = add_app(
        &platform.platform.tenancy,
        &mut work,
        (&project, &person),
        (ISSUER, APP),
    )
    .await;
    assert!(added.unwrap().is_ok());
    work.commit().await.unwrap();
    let read = Call::new("GET", APPS, &[&platform.project]).with_token(&token);
    let listed = platform.send(read).await;
    assert_eq!(listed.status, 200);
    let issuers = listed.json()["issuers"].clone();
    // The team issuer, where the admin signs in, is no provider of the project's apps.
    assert_eq!(issuers.as_array().unwrap().len(), 1, "{issuers}");
    assert_eq!(issuers[0]["issuer"], ISSUER);
    let app = &issuers[0]["apps"][0];
    assert_eq!(
        (&app["client_id"], &app["added_by"]),
        (&json!(APP), &json!(admin))
    );
}
