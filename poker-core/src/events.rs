use crate::betting::Action;
use crate::cards::Card;
use crate::chips::Chips;
use crate::player::{HandId, PlayerId};
use crate::state::Street;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Event {
    HandStarted {
        hand_id: HandId,
        button: PlayerId,
    },
    BlindPosted {
        player: PlayerId,
        amount: Chips,
        big: bool,
    },
    CardsDealt {
        player: PlayerId,
    },
    ActionTaken {
        player: PlayerId,
        action: Action,
        paid: Chips,
        /// The acting player's resulting contribution on the current street.
        total: Chips,
    },
    StreetAdvanced {
        street: Street,
    },
    BoardDealt {
        cards: Vec<Card>,
    },
    PlayerFolded {
        player: PlayerId,
    },
    PlayerAllIn {
        player: PlayerId,
    },
    PotAwarded {
        amount: Chips,
        winners: Vec<PlayerId>,
    },
    HandCompleted {
        hand_id: HandId,
    },
}
