#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EvalError {
    WrongCardCount,
    DuplicateCard,
    IncompleteBoard,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum GameError {
    InvalidConfig,
    DuplicatePlayer,
    DuplicateSeat,
    PlayerNotFound,
    HandAlreadyRunning,
    NotEnoughPlayers,
    InvalidDeck,
    HandNotRunning,
    WrongActor,
    IllegalAction,
    AmountOverflow,
    InvalidBoard,
}
