//! A bond showing, as Desktop shows it out on the desktop: best friends who have been apart a
//! while meet again with a bounce and a little dance; rivals square up; a friend standing by takes
//! the part of one who is teased, drawing itself up at the teaser or going to its friend with its
//! paws out; and a jealous one whose best friend has a game with somebody it is not fond of huffs
//! at them. Each is one of Desktop's two-step moments (`formiga_core::BeatKind`), put together
//! from the same poses in the same order and drawn with the same faces.
//!
//! Only what shows. Nothing here changes how anyone stands with anyone: Home sends no feelings
//! back, so a friend who stands up for another is no crosser for it once the house is closed.

use super::{Life, Part, Presence};
use crate::actor::Pose;
use crate::art::cues::Cue;
use crate::feelings::Standings;
use crate::house::House;
use crate::household::{Household, Id};
use formiga_art::ExpressionKind;
use formiga_core::{BeatKind, Gesture};
use formiga_home_contract::HomeStanding;
use formiga_travel::Band;

/// Best friends apart this long meet again with a bounce, as on the desktop.
pub(super) const REUNION_AFTER: f32 = 300.0;
/// Rivals apart this long square up when they meet.
pub(super) const SQUARE_UP_AFTER: f32 = 90.0;
/// How likely a friend standing by is to take the part of one who is teased.
const STEPS_IN: f32 = 0.7;
/// How likely a jealous one is to huff at its best friend's other company.
const ENVIES: f32 = 0.3;

/// One of Desktop's two-step moments as a pose, and how long it lasts: the first pose, then the
/// second from the same point in it Desktop goes on from, each with Desktop's face for it.
pub(super) fn moment(kind: BeatKind) -> Option<(Pose, f32)> {
    use ExpressionKind as E;
    let (first, first_face, split, second, second_face, length, cue) = match kind {
        // A look at what happened, then squared up with a foot going.
        BeatKind::StandUp => (
            Gesture::Watch,
            E::Startled,
            0.2,
            Gesture::Stomp,
            E::Determined,
            2.2,
            Cue::Grumble,
        ),
        // A paw out to it, then close in with both, patting.
        BeatKind::Comfort => (
            Gesture::Reach,
            E::Worried,
            0.3,
            Gesture::Tend,
            E::Affectionate,
            2.6,
            Cue::Heart,
        ),
        // Both paws up, and then a dance.
        BeatKind::Reunion => (
            Gesture::Cheer,
            E::Joy,
            0.4,
            Gesture::Bop,
            E::Affectionate,
            2.8,
            Cue::Heart,
        ),
        // Chin up and a flourish, then down low.
        BeatKind::SquareUp => (
            Gesture::Strut,
            E::Smug,
            0.55,
            Gesture::Crouch,
            E::Determined,
            2.4,
            Cue::Bang,
        ),
        _ => return None,
    };
    let pose = Pose::new(first, first_face)
        .then(length * split, second, second_face)
        .with_cue(cue);
    Some((pose, length))
}

impl Life {
    /// How two meeting greet each other, if as more than a hello: best friends with nothing
    /// between them, apart a good while, with a reunion; rivals apart a little while, squaring up.
    /// The same for both of them, since it is read from when they were last together.
    pub(super) fn meeting(
        &self,
        household: &Household,
        a: Id,
        b: Id,
        now: f32,
    ) -> Option<BeatKind> {
        let snapshot = &household.snapshot;
        let apart = self
            .met
            .get(&(a.min(b), a.max(b)))
            .map_or(f32::INFINITY, |at| now - at);
        let best_friends = snapshot
            .standing_of(a, b)
            .is_some_and(|pair| pair.standing == HomeStanding::BestFriends);
        if best_friends && !snapshot.uneasy(a, b) && apart >= REUNION_AFTER {
            Some(BeatKind::Reunion)
        } else if snapshot.rivals(a, b) && apart >= SQUARE_UP_AFTER {
            Some(BeatKind::SquareUp)
        } else {
            None
        }
    }

    /// Two have just been together: when, for the next time they meet.
    pub(super) fn met(&mut self, a: Id, b: Id, now: f32) {
        self.met.insert((a.min(b), a.max(b)), now);
    }

    /// `teaser` has just teased `teased`: its fondest friend standing by, in the same room and
    /// free to, may take its part. One who stands up for its friends draws itself up at the
    /// teaser and stamps a foot, unless it is shy of the teaser itself; anyone else goes to its
    /// friend with its paws out.
    pub(super) fn step_in(
        &mut self,
        household: &Household,
        house: &House,
        teaser: Id,
        teased: Id,
        now: f32,
    ) {
        let (Some(t), Some(v)) = (self.index(teaser), self.index(teased)) else {
            return;
        };
        let room = house.room_of_point(self.actors[v].pos);
        let fondest = household
            .everyone()
            .filter(|friend| friend.id != teaser && friend.id != teased)
            .filter(|friend| household.close(friend.id, teased))
            .filter_map(|friend| {
                let index = self.index(friend.id)?;
                (self.standing_by(house, index, room)).then_some((friend, index))
            })
            .max_by_key(|(friend, _)| {
                let bond = household.bond(friend.id, teased);
                (bond.warmth, bond.familiarity, std::cmp::Reverse(friend.id))
            });
        let Some((friend, f)) = fondest else {
            return;
        };
        if self.moment_dice.next() >= STEPS_IN {
            return;
        }
        let stands_up = friend.character.stands_up_for_friends()
            && !household.snapshot.wary_of(friend.id, teaser);
        let (kind, towards) = if stands_up {
            (BeatKind::StandUp, self.actors[t].pos)
        } else {
            (BeatKind::Comfort, self.actors[v].pos)
        };
        self.show_moment(f, kind, towards, now);
    }

    /// `a` and `b` have started a game: a jealous one standing by in the same room, whose best
    /// friend is one of them and who is not fond of the other, may huff at the other. One huff is
    /// enough for one game.
    pub(super) fn envy(&mut self, household: &Household, house: &House, a: Id, b: Id, now: f32) {
        let Some(at) = self.index(a) else {
            return;
        };
        let room = house.room_of_point(self.actors[at].pos);
        let best = |one: Id, other: Id| {
            let best_friends = household
                .snapshot
                .standing_of(one, other)
                .is_some_and(|pair| pair.standing == HomeStanding::BestFriends);
            best_friends || household.bond(one, other).warmth >= Band::High
        };
        let fond = |one: Id, other: Id| household.bond(one, other).warmth >= Band::High;
        for onlooker in household.everyone() {
            let id = onlooker.id;
            if id == a || id == b || !onlooker.character.jealous {
                continue;
            }
            let other = if best(id, a) && !fond(id, b) && !household.family(id, b) {
                b
            } else if best(id, b) && !fond(id, a) && !household.family(id, a) {
                a
            } else {
                continue;
            };
            let Some(index) = self.index(id) else {
                continue;
            };
            if !self.standing_by(house, index, room) || self.moment_dice.next() >= ENVIES {
                continue;
            }
            let Some(o) = self.index(other) else {
                continue;
            };
            let towards = self.actors[o].pos;
            self.show_moment(index, BeatKind::Huff, towards, now);
            return;
        }
    }

    /// Whether `index` is about to see a moment and free to show it: in the house and in `room`,
    /// not handled, and doing nothing it was asked to, nothing with anyone, and nothing up on a
    /// piece.
    fn standing_by(&self, house: &House, index: usize, room: Option<u8>) -> bool {
        let mind = &self.minds[index];
        let actor = &self.actors[index];
        mind.presence.in_house()
            && mind.presence != Presence::Leaving
            && mind.handled.is_none()
            && !actor.hidden
            && house.room_of_point(actor.pos) == room
            && mind.plan.as_ref().is_none_or(|plan| {
                !plan.asked
                    && plan.part == Part::Leads
                    && plan.act.partner().is_none()
                    && plan.seat.is_none()
            })
    }

    /// `index` leaves off what it was doing, turns to `towards`, and shows one of Desktop's
    /// moments: a huff in one pose, or one of the two-step ones. With motion reduced, it holds
    /// each step, and cuts from one to the other.
    fn show_moment(&mut self, index: usize, kind: BeatKind, towards: (f32, f32), now: f32) {
        let (pose, length) = match kind {
            BeatKind::Huff => (
                Pose::new(Gesture::Huff, ExpressionKind::Grumpy).with_cue(Cue::Grumble),
                2.4,
            ),
            kind => match moment(kind) {
                Some(moment) => moment,
                None => return,
            },
        };
        let pose = if self.reduce_motion {
            pose.held()
        } else {
            pose
        };
        self.end(index, now, false);
        let actor = &mut self.actors[index];
        actor.stop();
        actor.face_towards(towards);
        actor.strike(pose, now);
        let mind = &mut self.minds[index];
        // Anything asked of it waits in its queue for the moment to pass.
        mind.dawdle_until = mind.dawdle_until.max(now + length);
    }
}
