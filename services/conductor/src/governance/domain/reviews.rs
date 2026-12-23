//! The review setting: while a project requires it, a version's changes pass only with the approval
//! of a project admin other than the person who deployed it, and, for a version whose deploy named
//! no one, with the approvals of two different project admins, the first of them kept as its
//! review. It is turned on only while the project has two project admins to approve.

use crate::ids::PersonId;

/// The fewest project admins a project needs to turn the review setting on, so someone other than
/// the person who deployed a version can approve it.
pub const REVIEW_ADMINS_MIN: u32 = 2;
/// How many different project admins approve the changes of a version whose deploy named no one,
/// while the setting requires a review.
const UNNAMED_APPROVALS: u32 = 2;

/// Why the review setting refuses a project admin.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ReviewRefusal {
    #[error("review.deployer")]
    Deployer,
    #[error("review.same_person")]
    SamePerson,
    #[error("review.too_few_admins")]
    TooFewAdmins,
}

impl ReviewRefusal {
    /// The refusal's code, which its answer and its entry in the record name.
    pub fn code(self) -> &'static str {
        match self {
            Self::Deployer => "review.deployer",
            Self::SamePerson => "review.same_person",
            Self::TooFewAdmins => "review.too_few_admins",
        }
    }
}

/// What a project admin's approval of a version's changes does: it passes them, or it is the first
/// of the two a version whose deploy named no one needs, and they keep waiting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Passing {
    Approves,
    Reviews,
}

impl Passing {
    /// How many more approvals the changes need once it is made.
    pub fn needed(self) -> u32 {
        match self {
            Self::Approves => 0,
            Self::Reviews => 1,
        }
    }
}

/// A version's changes as the review setting judges them: whether the project requires a review,
/// the person who deployed the version, and the project admin who reviewed it, if any.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Held<'a> {
    pub required: bool,
    pub deployed_by: Option<&'a PersonId>,
    pub reviewed_by: Option<&'a PersonId>,
}

/// What `person`'s approval of the changes `held` describes does. With the setting off it passes
/// them, as it does when someone else deployed the version; the deployer is refused. A version whose
/// deploy named no one is reviewed by the first project admin, and passed by another.
pub fn judge(held: &Held<'_>, person: &PersonId) -> Result<Passing, ReviewRefusal> {
    if !held.required {
        return Ok(Passing::Approves);
    }
    match (held.deployed_by, held.reviewed_by) {
        (Some(deployer), _) if deployer == person => Err(ReviewRefusal::Deployer),
        (None, Some(reviewer)) if reviewer == person => Err(ReviewRefusal::SamePerson),
        (None, None) => Ok(Passing::Reviews),
        (Some(_), _) | (None, Some(_)) => Ok(Passing::Approves),
    }
}

/// That the setting may become `required` in a project with `admins` project admins: turning it on
/// takes `REVIEW_ADMINS_MIN` of them; turning it off takes none.
pub fn settable(required: bool, admins: u32) -> Result<(), ReviewRefusal> {
    if required && admins < REVIEW_ADMINS_MIN {
        Err(ReviewRefusal::TooFewAdmins)
    } else {
        Ok(())
    }
}

/// A version's review, as reading it answers: whether the setting requires one, how many approvals
/// its changes hold that did not pass them, and how many more they need, none once they no longer
/// wait.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Review {
    pub required: bool,
    pub approvals: u32,
    pub needed: u32,
}

/// The review of the changes `held` describes, which wait or no longer do.
pub fn review(held: &Held<'_>, waits: bool) -> Review {
    let approvals = u32::from(held.reviewed_by.is_some());
    let needed = match (waits, held.required, held.deployed_by) {
        (false, _, _) => 0,
        (true, true, None) => UNNAMED_APPROVALS.saturating_sub(approvals),
        (true, _, _) => 1,
    };
    Review {
        required: held.required,
        approvals,
        needed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn person(last: char) -> PersonId {
        PersonId::parse(&format!("00000000-0000-4000-8000-00000000000{last}")).unwrap()
    }

    #[test]
    fn with_the_setting_on_the_deployer_is_refused_and_anyone_else_passes_the_changes() {
        let (deployer, other) = (person('1'), person('2'));
        let held = Held {
            required: true,
            deployed_by: Some(&deployer),
            reviewed_by: None,
        };
        assert_eq!(judge(&held, &deployer), Err(ReviewRefusal::Deployer));
        assert_eq!(judge(&held, &other), Ok(Passing::Approves));
        let off = Held {
            required: false,
            ..held
        };
        assert_eq!(judge(&off, &deployer), Ok(Passing::Approves));
    }

    #[test]
    fn a_version_naming_no_deployer_passes_only_with_two_different_project_admins() {
        let (first, second) = (person('1'), person('2'));
        let unreviewed = Held {
            required: true,
            deployed_by: None,
            reviewed_by: None,
        };
        assert_eq!(judge(&unreviewed, &first), Ok(Passing::Reviews));
        let reviewed = Held {
            reviewed_by: Some(&first),
            ..unreviewed
        };
        assert_eq!(judge(&reviewed, &first), Err(ReviewRefusal::SamePerson));
        assert_eq!(judge(&reviewed, &second), Ok(Passing::Approves));
        let off = Held {
            required: false,
            ..unreviewed
        };
        assert_eq!(judge(&off, &first), Ok(Passing::Approves));
        assert_eq!(Passing::Reviews.needed(), 1);
        assert_eq!(Passing::Approves.needed(), 0);
    }

    #[test]
    fn the_setting_is_turned_on_only_with_two_project_admins_and_off_always() {
        assert_eq!(settable(true, 1), Err(ReviewRefusal::TooFewAdmins));
        assert_eq!(settable(true, 0), Err(ReviewRefusal::TooFewAdmins));
        assert_eq!(settable(true, REVIEW_ADMINS_MIN), Ok(()));
        assert_eq!(settable(false, 0), Ok(()));
    }

    #[test]
    fn a_review_says_how_many_more_approvals_waiting_changes_need() {
        let (deployer, reviewer) = (person('1'), person('2'));
        let named = Held {
            required: true,
            deployed_by: Some(&deployer),
            reviewed_by: None,
        };
        let needs = |held: &Held<'_>, waits| {
            let review = review(held, waits);
            (review.required, review.approvals, review.needed)
        };
        assert_eq!(needs(&named, true), (true, 0, 1));
        assert_eq!(needs(&named, false), (true, 0, 0));
        let unnamed = Held {
            deployed_by: None,
            ..named
        };
        assert_eq!(needs(&unnamed, true), (true, 0, 2));
        let once = Held {
            reviewed_by: Some(&reviewer),
            ..unnamed
        };
        assert_eq!(needs(&once, true), (true, 1, 1));
        assert_eq!(needs(&once, false), (true, 1, 0));
        let off = Held {
            required: false,
            ..unnamed
        };
        assert_eq!(needs(&off, true), (false, 0, 1));
    }

    #[test]
    fn each_refusal_names_its_code() {
        for refusal in [
            ReviewRefusal::Deployer,
            ReviewRefusal::SamePerson,
            ReviewRefusal::TooFewAdmins,
        ] {
            assert_eq!(refusal.to_string(), refusal.code());
            assert!(refusal.code().starts_with("review."));
        }
    }
}
