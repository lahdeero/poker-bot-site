using System;
using G5.Logic;

namespace G5.ProtocolAdapter.Tests;

public static class ActionMapperTests
{
    private static LegalActions Legal(
        int toCall = 0,
        bool canFold = true,
        bool canCheck = true,
        bool canCall = false,
        int? minRaise = null,
        int? maxRaise = null) =>
        new(toCall, canFold, canCheck, canCall, minRaise, maxRaise);

    public static void Run()
    {
        FoldCheckCallShapes();
        RaiseShapesAndBounds();
        OffMenuAndUnavailableRaise();
        AllInAndFallback();
        InvalidInputs();
    }

    private static void FoldCheckCallShapes()
    {
        var action = ActionMapper.Map(ActionType.Fold, 0, Legal(canCheck: true), 0, 0, 500);
        Check.Equal(action.Kind, "fold", "fold maps to fold");

        action = ActionMapper.Map(ActionType.Fold, 0, Legal(canFold: false, canCheck: true), 0, 0, 500);
        Check.Equal(action.Kind, "check", "fold with can_fold=false falls back to check");

        action = ActionMapper.Map(ActionType.Check, 0, Legal(canCheck: true), 0, 0, 500);
        Check.Equal(action.Kind, "check", "check maps to check");

        action = ActionMapper.Map(ActionType.Call, 0, Legal(toCall: 20, canCheck: false, canCall: true), 0, 20, 500);
        Check.Equal(action.Kind, "call", "call maps to call");
        Check.True(action.Total is null, "call has no total");

        action = ActionMapper.Map(ActionType.Call, 0, Legal(canCheck: true), 0, 0, 500);
        Check.Equal(action.Kind, "check", "call with nothing to call maps to check");

        action = ActionMapper.Map(ActionType.Check, 0, Legal(toCall: 20, canCheck: false, canCall: true), 0, 20, 500);
        Check.Equal(action.Kind, "call", "check with can_check=false falls back to call");
    }

    private static void RaiseShapesAndBounds()
    {
        var legal = Legal(toCall: 0, canCheck: false, canCall: false, minRaise: 50, maxRaise: 500);
        var action = ActionMapper.Map(ActionType.Raise, 50, legal, heroStreetContribution: 0, currentBet: 0, heroStack: 500);
        Check.Equal(action.Kind, "bet", "raise with no current bet maps to bet");
        Check.Equal(action.Total, 50, "bet total uses hero contribution + byAmount");

        legal = Legal(toCall: 100, canCheck: false, canCall: true, minRaise: 200, maxRaise: 500);
        action = ActionMapper.Map(ActionType.Raise, 250, legal, heroStreetContribution: 100, currentBet: 200, heroStack: 400);
        Check.Equal(action.Kind, "raise_to", "raise facing a bet maps to raise_to");
        Check.Equal(action.Total, 350, "raise_to total uses hero contribution + byAmount");

        legal = Legal(toCall: 100, canCheck: false, canCall: true, minRaise: 200, maxRaise: 500);
        action = ActionMapper.Map(ActionType.Raise, 10, legal, heroStreetContribution: 100, currentBet: 200, heroStack: 400);
        Check.Equal(action.Kind, "raise_to", "below-min raise stays raise_to");
        Check.Equal(action.Total, 200, "below-min raise clamps up to min_raise_to");

        action = ActionMapper.Map(ActionType.Raise, 900, legal, heroStreetContribution: 100, currentBet: 200, heroStack: 400);
        Check.Equal(action.Kind, "all_in", "raise above max_raise_to maps to all_in");

        action = ActionMapper.Map(ActionType.Raise, 400, legal, heroStreetContribution: 100, currentBet: 200, heroStack: 400);
        Check.Equal(action.Kind, "all_in", "raise exactly at max_raise_to maps to all_in");
        Check.True(action.Total is null, "all_in has no total");

        action = ActionMapper.Map(ActionType.Raise, 399, legal, heroStreetContribution: 100, currentBet: 200, heroStack: 400);
        Check.Equal(action.Kind, "raise_to", "raise one below max stays raise_to");
        Check.Equal(action.Total, 499, "raise below max keeps clamped total");

        legal = Legal(toCall: 0, canCheck: false, canCall: false, minRaise: 20, maxRaise: 25);
        action = ActionMapper.Map(ActionType.Raise, 995, legal, heroStreetContribution: 5, currentBet: 0, heroStack: 995);
        Check.Equal(action.Kind, "all_in", "target above bounded max becomes all_in");
    }

    private static void OffMenuAndUnavailableRaise()
    {
        var legal = Legal(minRaise: 100, maxRaise: 20000);
        var action = ActionMapper.Map(ActionType.Raise, 137, legal, heroStreetContribution: 0, currentBet: 0, heroStack: 20000);
        Check.Equal(action.Kind, "bet", "off-menu pot-relative bet shape");
        Check.Equal(action.Total, 137, "off-menu bet total");

        legal = Legal(toCall: 137, canCheck: false, canCall: true, minRaise: 274, maxRaise: 20000);
        action = ActionMapper.Map(ActionType.Raise, 453, legal, heroStreetContribution: 0, currentBet: 137, heroStack: 19900);
        Check.Equal(action.Kind, "raise_to", "off-menu bet face raise shape");
        Check.Equal(action.Total, 453, "off-menu raise total");

        legal = Legal(toCall: 100, canCheck: false, canCall: true);
        action = ActionMapper.Map(ActionType.Raise, 300, legal, heroStreetContribution: 0, currentBet: 100, heroStack: 1000);
        Check.Equal(action.Kind, "call", "raise without bounds falls back to call");

        legal = Legal(canCheck: true, canFold: true);
        action = ActionMapper.Map(ActionType.Raise, 300, legal, heroStreetContribution: 0, currentBet: 0, heroStack: 1000);
        Check.Equal(action.Kind, "check", "raise without bounds falls back to check");

        legal = Legal(toCall: 100, canCheck: false, canCall: false, canFold: true);
        action = ActionMapper.Map(ActionType.Raise, 300, legal, heroStreetContribution: 0, currentBet: 100, heroStack: 1000);
        Check.Equal(action.Kind, "fold", "raise without bounds falls back to fold");

        legal = Legal(toCall: 100, canCheck: false, canCall: false, canFold: false);
        Check.Throws<InvalidOperationException>(
            () => ActionMapper.Map(ActionType.Raise, 300, legal, 0, 100, 1000),
            "no legal fallback must fail explicitly");
    }

    private static void AllInAndFallback()
    {
        var legal = Legal(toCall: 20, canCheck: false, canCall: true, minRaise: 100, maxRaise: 500);
        var action = ActionMapper.Map(ActionType.AllIn, 480, legal, 20, 20, 480);
        Check.Equal(action.Kind, "all_in", "all_in maps directly");
        Check.True(action.Total is null, "all_in has no total");

        action = ActionMapper.Map(ActionType.AllIn, 0, Legal(canCheck: true), 0, 0, 0);
        Check.Equal(action.Kind, "check", "all_in with zero stack falls back to legal check");

        legal = Legal(toCall: 20, canCheck: false, canCall: true, minRaise: null, maxRaise: null);
        action = ActionMapper.Map(ActionType.AllIn, 20, legal, 0, 20, 20);
        Check.Equal(action.Kind, "all_in", "all_in equal to the call amount is a legal all-in call");

        legal = Legal(toCall: 20, canCheck: false, canCall: true, minRaise: null, maxRaise: null);
        action = ActionMapper.Map(ActionType.AllIn, 100, legal, 0, 20, 100);
        Check.Equal(action.Kind, "call", "all_in over a short all-in without raise bounds falls back to call");
    }

    private static void InvalidInputs()
    {
        var legal = Legal(toCall: 0, canCheck: false, canCall: false, canFold: false);
        Check.Throws<InvalidOperationException>(
            () => ActionMapper.Map(ActionType.Fold, 0, legal, 0, 0, 100),
            "fold without any legal fallback must fail");
        Check.Throws<InvalidOperationException>(
            () => ActionMapper.Map(ActionType.Raise, -1, Legal(minRaise: 10, maxRaise: 100), 0, 0, 100),
            "negative byAmount must fail");
        Check.Throws<InvalidOperationException>(
            () => ActionMapper.Map(ActionType.Raise, 10, Legal(minRaise: 100, maxRaise: 50), 0, 0, 100),
            "min_raise_to > max_raise_to must fail");
        Check.Throws<InvalidOperationException>(
            () => ActionMapper.Map(ActionType.NoAction, 0, Legal(canCheck: true), 0, 0, 100),
            "NoAction must fail");
    }
}
