import { expect, test, type Page } from "@playwright/test";
import { installMockBff, makeFoldHand, makeShowdownHand, mockBots, mockGame, mockParticipants } from "./mock-backend";

async function waitForActionState(page: Page, previousRequestId: string | null) {
  await page.waitForFunction(previous => {
    if (document.querySelector('[aria-label="Hand result"]') || document.querySelector('[aria-label="Session summary"]')) return true;
    const prompt = document.querySelector<HTMLElement>(".play-turn");
    return Boolean(prompt && prompt.dataset.requestId && prompt.dataset.requestId !== previous);
  }, previousRequestId, { timeout: 20_000 });
}

async function clickAction(page: Page, locator: ReturnType<Page["locator"]>) {
  const previous = await page.locator(".play-turn").getAttribute("data-request-id");
  await locator.click();
  await page.waitForTimeout(30);
  await waitForActionState(page, previous);
}

async function startPlaySession(page: Page, options: { botName: string }) {
  await page.goto("/play");
  await expect(page.getByRole("heading", { name: /Play with bots/ })).toBeVisible();
  await expect(page.getByLabel(/Max hands/)).toHaveCount(0);
  await expect(page.getByText("Open-ended", { exact: true })).toBeVisible();
  await page.getByRole("button", { name: `Add ${options.botName} seat` }).click();
  await expect(page.getByText("1 SELECTED", { exact: true })).toBeVisible();
  await page.getByRole("button", { name: /Take a seat/ }).click();
  await expect(page).toHaveURL(/\/play\/\d+$/);
  await expect(page.locator(".table-stage")).toBeVisible({ timeout: 20_000 });
}

test("play entry points, setup, live privacy, betting, automatic next hand, and open-ended leave", async ({ page }) => {
  const playUpdates: { state: Record<string, any> }[] = [];
  page.on("websocket", socket => {
    socket.on("framereceived", event => {
      try {
        const message = JSON.parse(String(event.payload)) as { type?: string; state?: Record<string, any> };
        if (message.type === "play.updated" && message.state) playUpdates.push({ state: message.state });
      } catch {
        // Ignore non-JSON frames.
      }
    });
  });

  await page.goto("/matches");
  const header = page.locator("header");
  await expect(header.getByRole("link", { name: "Play", exact: true })).toBeVisible();
  await expect(header.getByRole("link", { name: "+ New match", exact: true })).toBeVisible();
  await expect(page.getByRole("link", { name: "Play with bots", exact: true })).toBeVisible();
  await header.getByRole("link", { name: "Play", exact: true }).click();
  await expect(page).toHaveURL(/\/play$/);
  await expect(page.getByRole("heading", { name: /Play with bots/ })).toBeVisible();
  await expect(page.locator(".play-hero-seat")).toContainText("You");
  await expect(page.locator(".bot-card", { hasText: "Calling Station" })).toBeVisible();
  await expect(page.getByLabel(/Max hands/)).toHaveCount(0);
  await expect(page.getByText("Open-ended", { exact: true })).toBeVisible();
  await expect(page.locator(".review-line", { hasText: "Blinds" })).toContainText("0.5 BB / 1 BB");

  await page.getByRole("button", { name: "Add Calling Station seat" }).click();
  await expect(page.locator(".play-seat-chip", { hasText: "Calling Station A" })).toBeVisible();
  await page.getByRole("button", { name: /Take a seat/ }).click();
  await expect(page).toHaveURL(/\/play\/\d+$/);
  const gameId = new URL(page.url()).pathname.split("/").pop()!;
  expect(gameId).toMatch(/^\d+$/);
  await expect(page.locator(".table-seat")).toHaveCount(2, { timeout: 20_000 });
  expect(await page.evaluate(id => sessionStorage.getItem(`poker-play-token:${id}`), gameId)).toBeTruthy();
  await expect(page.locator(".play-table-heading .eyebrow")).toHaveCount(0);
  await expect(page.locator(".play-table-heading h1")).toHaveText(/^Hand \d+$/);
  await expect(page.locator(".play-table-heading p")).toContainText("Blinds 0.5 BB / 1 BB · You vs Calling Station A");
  const playStageBox = await page.locator(".play-stage").boundingBox();
  const playHeadingBox = await page.locator(".play-table-heading").boundingBox();
  expect(playStageBox).not.toBeNull();
  expect(playHeadingBox).not.toBeNull();
  expect(playHeadingBox!.x - playStageBox!.x).toBeLessThan(40);
  expect(playHeadingBox!.y - playStageBox!.y).toBeLessThan(40);

  await expect(page.getByRole("button", { name: "Fold", exact: true })).toBeVisible({ timeout: 20_000 });
  const heroSeat = page.locator(".table-seat", { hasText: "You" });
  const botSeat = page.locator(".table-seat", { hasText: "Calling Station A" });
  await expect(heroSeat.locator(".playing-card:not(.card-back)")).toHaveCount(2);
  await expect(botSeat.locator(".playing-card.card-back")).toHaveCount(2);
  await expect(page.getByTestId(/hole-cards-/).first()).toBeVisible();
  const stageBox = await page.locator(".table-stage").boundingBox();
  const heroBox = await heroSeat.boundingBox();
  expect(stageBox).not.toBeNull();
  expect(heroBox).not.toBeNull();
  expect(Math.abs((heroBox!.x + heroBox!.width / 2) - (stageBox!.x + stageBox!.width / 2))).toBeLessThan(12);
  expect(heroBox!.y + heroBox!.height / 2).toBeGreaterThan(stageBox!.y + stageBox!.height / 2);
  const cardBetOverlaps = await page.locator(".table-seat").evaluateAll(seats => seats.map(seat => {
    const cards = seat.querySelector(".seat-cards")!.getBoundingClientRect();
    const bet = seat.querySelector(".seat-bet")!;
    if (!bet) return false;
    const betRect = bet.getBoundingClientRect();
    return !(cards.right <= betRect.left || betRect.right <= cards.left || cards.bottom <= betRect.top || betRect.bottom <= cards.top);
  }));
  expect(cardBetOverlaps.every(overlap => !overlap)).toBe(true);
  const topBetBoxGap = await botSeat.evaluate(seat => {
    const box = seat.querySelector(".seat-box")!.getBoundingClientRect();
    const bet = seat.querySelector(".seat-bet")!.getBoundingClientRect();
    return bet.top - box.bottom;
  });
  expect(topBetBoxGap).toBeGreaterThan(0);
  expect(topBetBoxGap).toBeLessThan(24);
  await expect(page.locator(".play-street-row")).toHaveCount(0);
  await expect(page.locator(".action-trail")).toHaveCount(0);
  await expect(page.getByRole("button", { name: "All-in", exact: true })).toHaveCount(0);
  await expect(page.locator(".play-range")).toHaveCount(0);

  const callButton = page.getByRole("button", { name: /^Call / });
  if (await callButton.isVisible()) await clickAction(page, callButton);

  let usedBet = false;
  for (let step = 0; step < 30; step += 1) {
    if (await page.locator('[aria-label="Hand result"]').isVisible()) break;
    const check = page.getByRole("button", { name: "Check", exact: true });
    const call = page.getByRole("button", { name: /^Call / });
    const fold = page.getByRole("button", { name: "Fold", exact: true });
    const raiseInput = page.locator(".play-raise-control input");
    if (await check.isVisible()) {
      if (!usedBet && await raiseInput.isVisible()) {
        const min = await raiseInput.getAttribute("min");
        await raiseInput.fill(min ?? "2");
        const betButton = page.getByRole("button", { name: /^Bet$/ });
        await clickAction(page, betButton);
        usedBet = true;
      } else {
        await clickAction(page, check);
      }
    } else if (await call.isVisible()) {
      await clickAction(page, call);
    } else if (await fold.isVisible()) {
      await clickAction(page, fold);
    } else {
      await page.waitForTimeout(50);
    }
  }

  await expect(page.locator('[aria-label="Hand result"]')).toBeVisible({ timeout: 20_000 });
  await expect(page.locator('.table-stage[data-result="true"]')).toBeVisible();
  await expect(botSeat.locator(".playing-card.card-back")).toHaveCount(0);
  await expect(heroSeat.locator(".playing-card:not(.card-back)")).toHaveCount(2);
  await expect(page.locator(".play-hands")).toHaveCount(0);
  await expect(page.locator(".play-layout .hand-rail")).toHaveCount(0);

  const activeUpdates = playUpdates.filter(update => !update.state.result);
  expect(activeUpdates.length).toBeGreaterThan(0);
  for (const update of activeUpdates) {
    const players = update.state.players as Record<string, unknown>[];
    expect(players.every(player => !("hole_cards" in player))).toBe(true);
    expect(Array.isArray(update.state.hero?.hole_cards)).toBe(true);
    expect(update.state.hero.hole_cards).toHaveLength(2);
  }
  const resultUpdate = playUpdates.find(update => update.state.result);
  expect(resultUpdate?.state.result.hole_cards).toHaveLength(2);
  await expect(page.getByRole("button", { name: /Next hand/ })).toHaveCount(0);

  await expect(page.locator(".play-table-heading h1")).toHaveText("Hand 2", { timeout: 20_000 });
  await expect(page.locator('.table-stage[data-result="false"]')).toBeVisible({ timeout: 20_000 });
  await expect(page.getByRole("button", { name: "Fold", exact: true })).toBeVisible({ timeout: 20_000 });
  await page.getByRole("button", { name: "Leave table", exact: true }).click();
  await expect(page).toHaveURL(new RegExp(`/games/${gameId}$`));
  await expect(page.locator(".status")).toContainText(/stopped/i, { timeout: 20_000 });
  await expect(page.locator(".metric").filter({ hasText: "HANDS PLAYED" })).toContainText(/2\s*·\s*open-ended/i);
  await expect(page.locator(".hand-row")).toHaveCount(2);
  await expect(page.locator(".table-stage")).toBeVisible({ timeout: 20_000 });
  const viewerHero = page.locator('.table-stage .table-seat[data-hero="true"]');
  await expect(viewerHero).toContainText("You");
  const viewerStageBox = await page.locator(".table-stage").boundingBox();
  const viewerHeroBox = await viewerHero.boundingBox();
  expect(viewerStageBox).not.toBeNull();
  expect(viewerHeroBox).not.toBeNull();
  expect(Math.abs((viewerHeroBox!.x + viewerHeroBox!.width / 2) - (viewerStageBox!.x + viewerStageBox!.width / 2))).toBeLessThan(12);
  expect(viewerHeroBox!.y + viewerHeroBox!.height / 2).toBeGreaterThan(viewerStageBox!.y + viewerStageBox!.height / 2);
});

test("ended play session shows GAME OVER with View hands and Rematch", async ({ page }) => {
  await page.addInitScript(() => sessionStorage.setItem("poker-play-token:1", "test-token"));
  await installMockBff(page, {
    game: mockGame({ status: "stopped", stop_reason: "player_left", completed_hands: 0 }),
    participants: mockParticipants(),
    bots: mockBots(),
    hands: [],
    playState: {
      game_id: "1",
      match_id: "1",
      status: "stopped",
      human_player_id: "101",
      hand_number: "0",
      hand_id: "0",
      button_player_id: "101",
      actor_player_id: null,
      small_blind: "1",
      big_blind: "2",
      street: "preflop",
      board: [],
      pot: "0",
      players: [
        { player_id: "101", name: "You", seat: 0, stack: "200", street_contribution: "0", total_contribution: "0", folded: false, all_in: false, is_human: true },
        { player_id: "102", name: "Calling Station B", seat: 1, stack: "200", street_contribution: "0", total_contribution: "0", folded: false, all_in: false, is_human: false },
      ],
      starting_stacks: [
        { player_id: "101", seat: 0, stack: "200" },
        { player_id: "102", seat: 1, stack: "200" },
      ],
      actions: [],
      hero: { player_id: "101", hole_cards: [] },
      turn: null,
      result: null,
      pending_next_hand: false,
    },
  });

  await page.goto("/play/1");
  const summary = page.locator('[aria-label="Session summary"]');
  await expect(summary.getByRole("heading", { name: "GAME OVER", exact: true })).toBeVisible();
  await expect(summary.getByRole("link", { name: "View hands", exact: true })).toHaveAttribute("href", "/games/1");
  await expect(summary.getByRole("link", { name: "Rematch", exact: true })).toHaveAttribute("href", "/play");
  await expect(summary.getByRole("link", { name: "Matches", exact: true })).toHaveCount(0);
  await expect(summary.getByRole("link", { name: "Play again", exact: true })).toHaveCount(0);
});

test("play session token missing state and leaving mid-hand stops gracefully", async ({ page }) => {
  await page.goto("/play/999999");
  await expect(page.getByRole("heading", { name: "Play session not found in this browser" })).toBeVisible();
  await expect(page.getByRole("link", { name: "Play with bots" })).toBeVisible();
  await expect(page.getByRole("link", { name: "View completed hands" })).toBeVisible();

  await startPlaySession(page, { botName: "Calling Station" });
  const gameId = new URL(page.url()).pathname.split("/").pop()!;
  await expect(page.getByRole("button", { name: "Fold", exact: true })).toBeVisible({ timeout: 20_000 });
  await page.getByRole("button", { name: "Leave table", exact: true }).click();
  await expect(page).toHaveURL(new RegExp(`/games/${gameId}$`));
  await expect(page.locator(".status")).toContainText(/stopped/i, { timeout: 20_000 });
  await expect(page.locator(".hand-row")).toHaveCount(1, { timeout: 20_000 });
});


test("reconnects mid-turn and restores the pending human turn", async ({ page }) => {
  const playState = {
    game_id: "1",
    match_id: "1",
    status: "running",
    human_player_id: "1000001",
    hand_number: "1",
    hand_id: "1",
    button_player_id: "1000001",
    actor_player_id: "1000001",
    small_blind: "1",
    big_blind: "2",
    street: "preflop",
    board: [],
    pot: "3",
    players: [
      { player_id: "1000001", name: "You", seat: 0, stack: "199", street_contribution: "1", total_contribution: "1", folded: false, all_in: false, is_human: true },
      { player_id: "101", name: "Calling Station A", seat: 1, stack: "198", street_contribution: "2", total_contribution: "2", folded: false, all_in: false, is_human: false },
    ],
    starting_stacks: [
      { player_id: "1000001", seat: 0, stack: "200" },
      { player_id: "101", seat: 1, stack: "200" },
    ],
    actions: [
      { street: "preflop", player_id: "1000001", kind: "post_small_blind", total: "1" },
      { street: "preflop", player_id: "101", kind: "post_big_blind", total: "2" },
    ],
    hero: { player_id: "1000001", hole_cards: ["Kh", "Qd"] },
    turn: {
      request_id: "play-1-hand-1-turn-1",
      legal_actions: { to_call: "1", can_fold: true, can_check: false, can_call: true, min_raise_to: "4", max_raise_to: "200" },
    },
    result: null,
    pending_next_hand: false,
  };
  await page.addInitScript(() => sessionStorage.setItem("poker-play-token:1", "test-token"));
  const bff = await installMockBff(page, {
    game: mockGame({ status: "running", completed_hands: 0, requested_hands: 2 }),
    participants: [{ player_id: "1000001", name: "You", seat: 0, starting_stack: "200", final_stack: null, chip_delta: null }, ...mockParticipants().slice(0, 1)],
    bots: mockBots(),
    hands: [],
    partial: true,
    playState,
  });
  await page.goto("/play/1");
  await expect(page.locator(".table-seat")).toHaveCount(2);
  await expect(page.getByRole("button", { name: /^Call 0\.5 BB$/ })).toBeVisible();
  await expect(page.locator(".table-seat", { hasText: "You" }).locator(".playing-card:not(.card-back)")).toHaveCount(2);
  await expect(page.locator(".table-seat", { hasText: "Calling Station A" }).locator(".playing-card.card-back")).toHaveCount(2);
  const bottomDealer = await page.locator('.table-seat[data-hero="true"]').evaluate(seat => {
    const box = seat.querySelector(".seat-box")!.getBoundingClientRect();
    const cards = seat.querySelector(".seat-cards")!.getBoundingClientRect();
    const dealer = seat.querySelector(".dealer-marker")!.getBoundingClientRect();
    const bet = seat.querySelector(".seat-bet")?.getBoundingClientRect();
    const overlaps = (left: DOMRect, right: DOMRect) => !(left.right <= right.left || right.right <= left.left || left.bottom <= right.top || right.bottom <= left.top);
    return {
      dealerAboveBox: dealer.bottom <= box.top,
      dealerClearOfCards: !overlaps(dealer, cards),
      dealerClearOfBet: bet ? !overlaps(dealer, bet) : true,
    };
  });
  expect(bottomDealer.dealerAboveBox).toBe(true);
  expect(bottomDealer.dealerClearOfCards).toBe(true);
  expect(bottomDealer.dealerClearOfBet).toBe(true);

  await bff.closeSocket();
  await expect(page.locator(".notice")).toContainText("Connection lost");
  await expect(page.locator(".notice")).toHaveCount(0, { timeout: 10_000 });
  await expect(page.getByRole("button", { name: /^Call 0\.5 BB$/ })).toBeVisible();
  const subscribeCalls = bff.requests.filter(request => request.type === "play.subscribe");
  expect(subscribeCalls.length).toBeGreaterThanOrEqual(2);
  expect(subscribeCalls.every(request => request.payload.token === "test-token")).toBe(true);
});

test("action menu hides range hint and all-in and defaults postflop bet to half pot", async ({ page }) => {
  const playState = {
    game_id: "1",
    match_id: "1",
    status: "running",
    human_player_id: "101",
    hand_number: "1",
    hand_id: "1",
    button_player_id: "101",
    actor_player_id: "101",
    small_blind: "1",
    big_blind: "2",
    street: "flop",
    board: ["As", "7h", "2c"],
    pot: "40",
    players: [
      { player_id: "101", name: "You", seat: 0, stack: "180", street_contribution: "0", total_contribution: "20", folded: false, all_in: false, is_human: true },
      { player_id: "102", name: "Calling Station A", seat: 1, stack: "180", street_contribution: "0", total_contribution: "20", folded: false, all_in: false, is_human: false },
    ],
    starting_stacks: [
      { player_id: "101", seat: 0, stack: "200" },
      { player_id: "102", seat: 1, stack: "200" },
    ],
    actions: [
      { street: "preflop", player_id: "101", kind: "raise_to", total: "20" },
      { street: "preflop", player_id: "102", kind: "call", total: "20" },
    ],
    hero: { player_id: "101", hole_cards: ["Kh", "Qd"] },
    turn: {
      request_id: "play-1-hand-1-turn-1",
      legal_actions: { to_call: "0", can_fold: true, can_check: true, can_call: false, min_raise_to: "2", max_raise_to: "180" },
    },
    result: null,
    pending_next_hand: false,
  };
  await page.addInitScript(() => sessionStorage.setItem("poker-play-token:1", "test-token"));
  const bff = await installMockBff(page, {
    game: mockGame({ status: "running", completed_hands: 0, requested_hands: 2 }),
    participants: [{ player_id: "101", name: "You", seat: 0, starting_stack: "200", final_stack: null, chip_delta: null }, ...mockParticipants().slice(0, 1)],
    bots: mockBots(),
    hands: [],
    partial: true,
    playState,
  });
  await page.goto("/play/1");
  await expect(page.locator(".play-raise-control input")).toHaveValue("10");
  await expect(page.locator(".play-raise-control input")).toHaveAttribute("min", "1");
  await expect(page.locator(".play-raise-control input")).toHaveAttribute("max", "90");
  await expect(page.locator(".play-raise-control label")).toContainText("(BB)");
  await expect(page.getByRole("button", { name: "All-in", exact: true })).toHaveCount(0);
  await expect(page.locator(".play-range")).toHaveCount(0);
  await expect(page.getByText(/Min .* Max .* chips/)).toHaveCount(0);
  const actionMenuOffset = await page.locator(".play-actions").evaluate(node => {
    const menu = node.getBoundingClientRect();
    const children = [...node.children].map(child => child.getBoundingClientRect());
    const left = Math.min(...children.map(child => child.left));
    const right = Math.max(...children.map(child => child.right));
    return Math.abs((left + right) / 2 - (menu.left + menu.width / 2));
  });
  expect(actionMenuOffset).toBeLessThan(2);
  await page.getByRole("button", { name: "Bet", exact: true }).click();
  await expect.poll(() => bff.requests.find(request => request.type === "play.act")?.payload.action).toEqual({ kind: "bet", total: "20" });
});

test("play history tab replays previous hands while the live table stays subscribed", async ({ page }) => {
  const hand1 = makeShowdownHand(1);
  const hand2 = makeFoldHand(2);
  const playState = {
    game_id: "1",
    match_id: "1",
    status: "running",
    human_player_id: "101",
    hand_number: "3",
    hand_id: "3",
    button_player_id: "101",
    actor_player_id: "101",
    small_blind: "1",
    big_blind: "2",
    street: "preflop",
    board: [],
    pot: "3",
    players: [
      { player_id: "101", name: "You", seat: 0, stack: "199", street_contribution: "1", total_contribution: "1", folded: false, all_in: false, is_human: true },
      { player_id: "102", name: "Calling Station B", seat: 1, stack: "198", street_contribution: "2", total_contribution: "2", folded: false, all_in: false, is_human: false },
    ],
    starting_stacks: [
      { player_id: "101", seat: 0, stack: "200" },
      { player_id: "102", seat: 1, stack: "200" },
    ],
    actions: [
      { street: "preflop", player_id: "101", kind: "post_small_blind", total: "1" },
      { street: "preflop", player_id: "102", kind: "post_big_blind", total: "2" },
    ],
    hero: { player_id: "101", hole_cards: ["Kh", "Qd"] },
    turn: {
      request_id: "play-1-hand-3-turn-1",
      legal_actions: { to_call: "1", can_fold: true, can_check: false, can_call: true, min_raise_to: "4", max_raise_to: "200" },
    },
    result: null,
    pending_next_hand: false,
  };
  await page.addInitScript(() => sessionStorage.setItem("poker-play-token:1", "test-token"));
  const bff = await installMockBff(page, {
    game: mockGame({ status: "running", completed_hands: 2, requested_hands: 5 }),
    participants: mockParticipants(),
    bots: [{ id: "calling-station-b", name: "Calling Station B", player_id: "102", bot_type: "type-calling", description: "Checks or calls with every hand." }],
    hands: [hand1, hand2],
    partial: true,
    playState,
  });

  await page.goto("/play/1");
  const stage = page.locator(".play-stage");
  await expect(page.locator("#play-live-panel .table-stage")).toBeVisible();
  const tablist = page.getByRole("tablist", { name: "Table view" });
  await expect(tablist).toBeVisible();
  const stageBox = await stage.boundingBox();
  const tabsBox = await tablist.boundingBox();
  const headingBox = await page.locator(".play-table-heading").boundingBox();
  expect(stageBox).not.toBeNull();
  expect(tabsBox).not.toBeNull();
  expect(headingBox).not.toBeNull();
  expect(headingBox!.x - stageBox!.x).toBeLessThan(40);
  expect(headingBox!.y - stageBox!.y).toBeLessThan(40);
  expect(tabsBox!.y - stageBox!.y).toBeLessThan(40);
  const liveTab = page.getByRole("tab", { name: "Live", exact: true });
  const historyTab = page.getByRole("tab", { name: "History", exact: true });
  await expect(liveTab).toHaveAttribute("aria-selected", "true");
  await expect(historyTab).toHaveAttribute("aria-selected", "false");

  await historyTab.click();
  await expect(historyTab).toHaveAttribute("aria-selected", "true");
  await expect(liveTab).toHaveAttribute("aria-selected", "false");
  const historyPanel = page.locator("#play-history-panel");
  await expect(historyPanel).toBeVisible();
  await expect(page.locator("#play-live-panel")).toBeHidden();
  await expect(historyPanel.locator(".eyebrow")).toHaveText("HAND 002");
  await expect(historyPanel.getByTestId("play-history-uuid")).toHaveText(`UUID ${String(hand2.summary.uuid)}`);
  await expect.poll(() => bff.requests.some(request => request.type === "hands.get" && request.payload.hand_number === 2)).toBe(true);
  await expect(historyPanel.locator(".step-readout strong")).toHaveText("Step 1 / 3");
  await expect(historyPanel.locator(".table-stage")).toBeVisible();
  await expect(historyPanel.getByTestId("table-pot")).toHaveText("0 BB");

  await historyPanel.getByTestId("next-step").click();
  await expect(historyPanel.locator(".step-readout strong")).toHaveText("Step 2 / 3");
  await expect(historyPanel.locator(".trail-item.active strong")).toHaveText("Fold");
  await historyPanel.getByTestId("next-step").click();
  await expect(historyPanel.locator(".step-readout strong")).toHaveText("Step 3 / 3");
  await expect(historyPanel.locator(".table-stage[data-result='true']")).toBeVisible();
  await expect(historyPanel.getByTestId("seat-award-102")).toBeVisible();
  await expect(historyPanel.getByTestId("seat-award-102")).toContainText("1.5 BB");

  await page.keyboard.press("ArrowUp");
  await expect(historyPanel.locator(".eyebrow")).toHaveText("HAND 001");
  await expect(historyPanel.getByTestId("play-history-uuid")).toHaveText(`UUID ${String(hand1.summary.uuid)}`);
  await expect.poll(() => bff.requests.some(request => request.type === "hands.get" && request.payload.hand_number === 1)).toBe(true);
  await expect(historyPanel.locator(".step-readout strong")).toHaveText("Step 1 / 13");
  await page.keyboard.press("ArrowRight");
  await expect(historyPanel.locator(".step-readout strong")).toHaveText("Step 2 / 13");

  await bff.emit({ protocol_version: 1, type: "play.updated", game_id: "1", state: { ...playState, hand_number: "4", hand_id: "4" } });
  await liveTab.click();
  await expect(liveTab).toHaveAttribute("aria-selected", "true");
  await expect(page.locator("#play-live-panel")).toBeVisible();
  await expect(historyPanel).toBeHidden();
  await expect(page.locator(".play-table-heading h1")).toHaveText("Hand 4");
  await expect(page.locator("#play-live-panel .table-stage")).toBeVisible();
});

test("post-session viewer anchors the marked human seat bottom-middle", async ({ page }) => {
  const hand = makeShowdownHand(1);
  const participants = mockParticipants().map(participant => participant.player_id === "102"
    ? { ...participant, name: "You", is_human: true }
    : { ...participant, is_human: false });
  await installMockBff(page, {
    game: mockGame({ status: "completed", completed_hands: 1, requested_hands: 1 }),
    participants,
    bots: mockBots().filter(bot => bot.player_id === "101"),
    hands: [hand],
  });

  await page.goto("/games/1?hand=1&step=0");
  await expect(page.locator(".table-stage")).toBeVisible();
  const heroSeat = page.locator('.table-stage .table-seat[data-hero="true"]');
  await expect(heroSeat).toHaveAttribute("data-player-id", "102");
  await expect(heroSeat).toContainText("You");
  const stageBox = await page.locator(".table-stage").boundingBox();
  const heroBox = await heroSeat.boundingBox();
  expect(stageBox).not.toBeNull();
  expect(heroBox).not.toBeNull();
  expect(Math.abs((heroBox!.x + heroBox!.width / 2) - (stageBox!.x + stageBox!.width / 2))).toBeLessThan(12);
  expect(heroBox!.y + heroBox!.height / 2).toBeGreaterThan(stageBox!.y + stageBox!.height / 2);
});
