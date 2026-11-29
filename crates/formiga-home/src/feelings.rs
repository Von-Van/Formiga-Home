//! How the pairs in the house stand, as Desktop has it since household version 14: its word for
//! each pair (best friends, rivals, shy of, …), and what one companion feels about another on its
//! own account, wary or cross. Read from the snapshot and nowhere else, so a household keeps the
//! distances it keeps on the desktop, and nothing here is written for a particular creature.

use crate::household::Id;
use crate::life::Act;
use formiga_home_contract::{HomeSnapshot, HomeStanding, PairStanding};
use formiga_travel::{Band, TravelerId};

/// What the snapshot says about how two in the house stand.
pub trait Standings {
    /// Desktop's word for how `a` and `b` stand, whichever way round they are named. None for a
    /// pair it wrote nothing for, and none for a word from a newer Desktop that this build does
    /// not know, which is no particular standing.
    fn standing_of(&self, a: Id, b: Id) -> Option<PairStanding>;

    /// Whether `who` is wary of `about`: it keeps its distance, does not sit or nap beside it,
    /// and answers its hello from behind its paws.
    fn wary_of(&self, who: Id, about: Id) -> bool;

    /// Whether `who` is cross with `about`: it turns down its company with a huff.
    fn cross_with(&self, who: Id, about: Id) -> bool;

    /// Whether the two keep their distance from each other: they are never put together.
    fn keep_apart(&self, a: Id, b: Id) -> bool;

    /// Whether the two are rivals: a playful pair cross with each other, who never pass up a
    /// contest.
    fn rivals(&self, a: Id, b: Id) -> bool;

    /// Whether there is something between the two just now, so that they are not paired up.
    /// From Desktop's word for the pair where it wrote one; for a household from an older
    /// Desktop, which wrote none, whether the two strongly avoid each other.
    fn uneasy(&self, a: Id, b: Id) -> bool;

    /// Whether `who` would rather not have `other`'s company at all just now: it is shy of it,
    /// cross with it, or the two keep apart. Rivals are cross with each other, but make a
    /// contest of it rather than keep away.
    fn keeps_off(&self, who: Id, other: Id) -> bool {
        self.keep_apart(who, other)
            || self.wary_of(who, other)
            || (self.cross_with(who, other) && !self.rivals(who, other))
    }

    /// Whether `who` turns down taking part in `act` when `leader` asks it to. A cross one
    /// turns down any company from the one it is cross with, a wary one anything that would bring
    /// it close to the one it is shy of, and two who keep apart anything at all together. Rivals
    /// never turn down a game or a show, and never take a hug or a seat together.
    fn turns_down(&self, who: Id, leader: Id, act: &Act) -> bool {
        let watched = matches!(act, Act::Greet(_) | Act::ShowTo(..) | Act::PutOnShowFor(..));
        let contest = watched
            || matches!(
                act,
                Act::PlayTogether(_) | Act::PlayWith(..) | Act::Tease(_)
            );
        if self.keep_apart(who, leader) {
            return true;
        }
        if self.wary_of(who, leader) && !watched {
            return true;
        }
        if self.rivals(who, leader) {
            return !contest;
        }
        self.cross_with(who, leader)
    }
}

impl Standings for HomeSnapshot {
    fn standing_of(&self, a: Id, b: Id) -> Option<PairStanding> {
        self.standing(TravelerId(a), TravelerId(b))
            .filter(|pair| pair.standing != HomeStanding::Unknown)
            .copied()
    }

    fn wary_of(&self, who: Id, about: Id) -> bool {
        let felt = self
            .feeling(TravelerId(who), TravelerId(about))
            .is_some_and(|feeling| feeling.wariness >= Band::Medium);
        felt || self.standing_of(who, about).is_some_and(|pair| {
            pair.standing == HomeStanding::ShyOf && pair.felt_by == Some(TravelerId(who))
        })
    }

    fn cross_with(&self, who: Id, about: Id) -> bool {
        let felt = self
            .feeling(TravelerId(who), TravelerId(about))
            .is_some_and(|feeling| feeling.irritation >= Band::Medium);
        felt || self.standing_of(who, about).is_some_and(|pair| {
            pair.standing == HomeStanding::CrossWith && pair.felt_by == Some(TravelerId(who))
        })
    }

    fn keep_apart(&self, a: Id, b: Id) -> bool {
        self.standing_of(a, b)
            .is_some_and(|pair| pair.standing == HomeStanding::KeepApart)
    }

    fn rivals(&self, a: Id, b: Id) -> bool {
        self.standing_of(a, b)
            .is_some_and(|pair| pair.standing == HomeStanding::Rivals)
    }

    fn uneasy(&self, a: Id, b: Id) -> bool {
        if self.wary_of(a, b)
            || self.wary_of(b, a)
            || self.cross_with(a, b)
            || self.cross_with(b, a)
        {
            return true;
        }
        match self.standing_of(a, b) {
            Some(pair) => pair.standing.uneasy(),
            None => {
                let (low, high) = (a.min(b), a.max(b));
                self.relationships
                    .iter()
                    .find(|pair| pair.a.0 == low && pair.b.0 == high)
                    .is_some_and(|pair| pair.avoidance >= Band::High)
            }
        }
    }
}

/// How the notebook says a pair stands, with `first` named first wherever the word is the pair's,
/// and worded from whoever feels it where only one of them does: "Mochi and Pip are best
/// friends", "Pip is shy of Mochi". None for a word this build does not know.
pub fn pair_line(pair: &PairStanding, first: (Id, &str), second: (Id, &str)) -> Option<String> {
    let (a, b) = (first.1, second.1);
    let one_sided = |word: &str| {
        let (felt, other) = if pair.felt_by == Some(TravelerId(second.0)) {
            (b, a)
        } else {
            (a, b)
        };
        format!("{felt} is {word} {other}")
    };
    let line = match pair.standing {
        HomeStanding::ShyOf => one_sided("shy of"),
        HomeStanding::CrossWith => one_sided("cross with"),
        HomeStanding::KeepApart => format!("{a} and {b} keep apart"),
        HomeStanding::Squabbles => format!("{a} and {b} squabble"),
        HomeStanding::Mischief => format!("{a} and {b} get up to mischief"),
        HomeStanding::OddCouple => format!("{a} and {b} are an odd couple"),
        HomeStanding::Rivals => format!("{a} and {b} are rivals"),
        HomeStanding::BestFriends => format!("{a} and {b} are best friends"),
        HomeStanding::Cozy => format!("{a} and {b} are cozy"),
        HomeStanding::Playmates => format!("{a} and {b} are playmates"),
        HomeStanding::WarmingUp => format!("{a} and {b} are warming up"),
        HomeStanding::Polite => format!("{a} and {b} are polite"),
        HomeStanding::Unknown => return None,
    };
    Some(line)
}

/// What a visitor is to the friend it came to see, in a word that fits after a name and an
/// apostrophe: "Mochi's best friend", "Mochi's rival".
pub fn friend_word(standing: Option<HomeStanding>) -> &'static str {
    match standing {
        Some(HomeStanding::BestFriends) => "best friend",
        Some(HomeStanding::Playmates) => "playmate",
        Some(HomeStanding::Rivals) => "rival",
        Some(HomeStanding::Mischief) => "partner in mischief",
        _ => "friend",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pair(standing: HomeStanding, felt_by: Option<Id>) -> PairStanding {
        PairStanding {
            a: TravelerId(1),
            b: TravelerId(2),
            standing,
            felt_by: felt_by.map(TravelerId),
        }
    }

    #[test]
    fn a_one_sided_standing_is_worded_from_whoever_feels_it() {
        let shy = pair(HomeStanding::ShyOf, Some(2));
        // Whichever of the two the notebook names first.
        assert_eq!(
            pair_line(&shy, (1, "Mochi"), (2, "Pip")).as_deref(),
            Some("Pip is shy of Mochi")
        );
        assert_eq!(
            pair_line(&shy, (2, "Pip"), (1, "Mochi")).as_deref(),
            Some("Pip is shy of Mochi")
        );
        let cross = pair(HomeStanding::CrossWith, Some(1));
        assert_eq!(
            pair_line(&cross, (2, "Pip"), (1, "Mochi")).as_deref(),
            Some("Mochi is cross with Pip")
        );
    }

    #[test]
    fn a_pair_s_own_standing_names_whoever_is_chosen_first() {
        let friends = pair(HomeStanding::BestFriends, None);
        assert_eq!(
            pair_line(&friends, (2, "Pip"), (1, "Mochi")).as_deref(),
            Some("Pip and Mochi are best friends")
        );
        assert_eq!(
            pair_line(&pair(HomeStanding::Unknown, None), (1, "a"), (2, "b")),
            None
        );
        assert_eq!(friend_word(Some(HomeStanding::Rivals)), "rival");
        assert_eq!(friend_word(Some(HomeStanding::Unknown)), "friend");
        assert_eq!(friend_word(None), "friend");
    }
}
