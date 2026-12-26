use poker_core::{Action, Card, Chips, Game, HoldemRules, Player, PlayerId, Rank, Suit};

fn main() {
    let mut deck = Vec::with_capacity(52);
    for rank in [
        Rank::Two,
        Rank::Three,
        Rank::Four,
        Rank::Five,
        Rank::Six,
        Rank::Seven,
        Rank::Eight,
        Rank::Nine,
        Rank::Ten,
        Rank::Jack,
        Rank::Queen,
        Rank::King,
        Rank::Ace,
    ] {
        for suit in [Suit::Clubs, Suit::Diamonds, Suit::Hearts, Suit::Spades] {
            deck.push(Card::new(rank, suit));
        }
    }

    let mut game = Game::new(HoldemRules {
        small_blind: Chips(1),
        big_blind: Chips(2),
    })
    .expect("valid blinds");
    game.add_player(Player {
        id: PlayerId(1),
        seat: 1,
        stack: Chips(100),
    })
    .unwrap();
    game.add_player(Player {
        id: PlayerId(2),
        seat: 2,
        stack: Chips(100),
    })
    .unwrap();
    game.start_hand(deck).expect("valid deck");

    while let Ok(Some(actor)) = game.current_actor() {
        let legal = game.legal_actions_for_current_player().unwrap();
        let action = if legal.can_check {
            Action::Check
        } else {
            Action::Call
        };
        println!("{actor:?}: {action:?}");
        game.apply_action(actor, action).unwrap();
    }

    println!("Result: {:#?}", game.last_result().expect("hand completed"));
    println!("Stacks: {:#?}", game.players());
}
