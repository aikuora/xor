//! Which of the calls a running run asks for may leave: one to an endpoint its tool uses, with a
//! Grant that applies and a live credential, as the run's next call, up to `CALLS_MAX`, and at most
//! one to an endpoint whose effect, as the project admin approved it with its Grant, is a write.

use crate::governance::{Endpoint, Standing};

/// The most calls one run may make.
pub const CALLS_MAX: u32 = 16;

/// Why a run's call may not leave.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    NotRunning,
    NotUsed,
    NoGrant,
    CredentialRevoked,
    OutOfSequence,
    TooManyCalls,
    /// A run writes at most once, since an approval covers its tool's input, not each call's body.
    SecondWrite,
}

impl Refusal {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NotRunning => "not_running",
            Self::NotUsed => "not_used",
            Self::NoGrant => "no_grant",
            Self::CredentialRevoked => "credential_revoked",
            Self::OutOfSequence => "out_of_sequence",
            Self::TooManyCalls => "too_many_calls",
            Self::SecondWrite => "second_write",
        }
    }
}

/// A call of the run its record keeps, by where it went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sent {
    pub connector: String,
    pub method: String,
    pub path: String,
}

impl Sent {
    fn went_to(&self, endpoint: &Endpoint) -> bool {
        self.connector == endpoint.connector
            && self.method == endpoint.method.as_str()
            && self.path == endpoint.path
    }
}

/// What decides one call a running run asks for, read together: the endpoint as its tool uses it,
/// where its Grant and its connector's credential stand, every endpoint a Grant of the tool approved
/// as a write, revoked ones included, and the run's calls recorded so far.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallFacts {
    pub endpoint: Endpoint,
    pub grant: Standing,
    pub credential: Standing,
    pub writes: Vec<Endpoint>,
    pub sent: Vec<Sent>,
}

/// Whether the call `facts` describe may leave as the run's call of `sequence`. A recorded call
/// counts as a write when it went where any write Grant of the tool points, so a Grant changed or
/// revoked since never lets a second write through.
pub fn judge(facts: &CallFacts, sequence: u32) -> Result<(), Refusal> {
    if facts.grant != Standing::Applies {
        return Err(Refusal::NoGrant);
    }
    if facts.credential != Standing::Applies {
        return Err(Refusal::CredentialRevoked);
    }
    if sequence > CALLS_MAX {
        return Err(Refusal::TooManyCalls);
    }
    let next = u32::try_from(facts.sent.len())
        .unwrap_or(u32::MAX)
        .saturating_add(1);
    if sequence != next {
        return Err(Refusal::OutOfSequence);
    }
    let writes = facts.writes.contains(&facts.endpoint);
    let wrote = facts
        .sent
        .iter()
        .any(|sent| facts.writes.iter().any(|write| sent.went_to(write)));
    if writes && wrote {
        return Err(Refusal::SecondWrite);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::governance::Method;
    use crate::ids::{GrantId, RevocationId};

    use super::*;

    fn endpoint(name: &str, method: Method) -> Endpoint {
        Endpoint {
            connector: "notes".to_owned(),
            name: name.to_owned(),
            method,
            path: format!("/notes/{name}"),
        }
    }

    fn sent(to: &Endpoint) -> Sent {
        Sent {
            connector: to.connector.clone(),
            method: to.method.as_str().to_owned(),
            path: to.path.clone(),
        }
    }

    /// A call to `asked`, with `create` the tool's one write, after `sent`.
    fn facts(asked: &Endpoint, sent: &[Endpoint]) -> CallFacts {
        CallFacts {
            endpoint: asked.clone(),
            grant: Standing::Applies,
            credential: Standing::Applies,
            writes: vec![endpoint("create", Method::Post)],
            sent: sent.iter().map(self::sent).collect(),
        }
    }

    fn revoked() -> Standing {
        let grant = GrantId::parse("4b2e8d1c-6a3f-4e9b-8c7d-2f1a0e9b8c7d").unwrap();
        Standing::Revoked(RevocationId::from(grant))
    }

    #[test]
    fn the_next_call_leaves_while_its_grant_and_credential_allow_it() {
        let list = endpoint("list", Method::Get);
        assert_eq!(judge(&facts(&list, &[]), 1), Ok(()));
        assert_eq!(
            judge(&facts(&list, &[list.clone(), list.clone()]), 3),
            Ok(())
        );
        let mut ungranted = facts(&list, &[]);
        ungranted.grant = revoked();
        assert_eq!(judge(&ungranted, 1), Err(Refusal::NoGrant));
        ungranted.grant = Standing::Missing;
        assert_eq!(judge(&ungranted, 1), Err(Refusal::NoGrant));
        let mut keyless = facts(&list, &[]);
        keyless.credential = revoked();
        assert_eq!(judge(&keyless, 1), Err(Refusal::CredentialRevoked));
    }

    #[test]
    fn only_the_next_sequence_up_to_the_most_calls_leaves() {
        let list = endpoint("list", Method::Get);
        let one = facts(&list, std::slice::from_ref(&list));
        for wrong in [0, 1, 3] {
            assert_eq!(judge(&one, wrong), Err(Refusal::OutOfSequence), "{wrong}");
        }
        let full = facts(&list, &vec![list.clone(); 16]);
        assert_eq!(judge(&full, 17), Err(Refusal::TooManyCalls));
        let fifteen = facts(&list, &vec![list.clone(); 15]);
        assert_eq!(judge(&fifteen, 16), Ok(()));
    }

    #[test]
    fn a_run_writes_once_and_reads_beyond_it() {
        let create = endpoint("create", Method::Post);
        let list = endpoint("list", Method::Get);
        assert_eq!(
            judge(&facts(&create, std::slice::from_ref(&list)), 2),
            Ok(())
        );
        assert_eq!(
            judge(&facts(&list, std::slice::from_ref(&create)), 2),
            Ok(())
        );
        assert_eq!(
            judge(&facts(&create, &[list.clone(), create.clone()]), 3),
            Err(Refusal::SecondWrite)
        );
        let mut two_writes = facts(&endpoint("delete", Method::Delete), &[create]);
        two_writes.writes.push(endpoint("delete", Method::Delete));
        assert_eq!(judge(&two_writes, 2), Err(Refusal::SecondWrite));
    }

    #[test]
    fn refusals_have_the_names_the_work_contract_lists() {
        // A new refusal does not compile here until it is matched: list it in the contract too.
        let listed = |refusal: Refusal| match refusal {
            Refusal::NotRunning
            | Refusal::NotUsed
            | Refusal::NoGrant
            | Refusal::CredentialRevoked
            | Refusal::OutOfSequence
            | Refusal::TooManyCalls
            | Refusal::SecondWrite => protocol::CALL_REFUSALS.contains(&refusal.as_str()),
        };
        let every = [
            Refusal::NotRunning,
            Refusal::NotUsed,
            Refusal::NoGrant,
            Refusal::CredentialRevoked,
            Refusal::OutOfSequence,
            Refusal::TooManyCalls,
            Refusal::SecondWrite,
        ];
        assert!(every.into_iter().all(listed));
        assert_eq!(every.len(), protocol::CALL_REFUSALS.len());
    }
}
