import { expect, test, type Page } from "@playwright/test";
import { installMockBff, mockBots, mockGame, mockParticipants } from "./mock-backend";

async function waitForActionState(page: Page, previousRequestId: string | null) {
  await page.waitForFunction(previous => {
    if (document.querySelector('[aria-label="Hand result"]') || document.querySelector('[aria-label="Session summary"]')) return true;
    const prompt = document.querySelector<HTMLElement>(".play-turn-prompt");
    return Boolean(prompt && prompt.dataset.requestId && prompt.dataset.requestId !== previous);
  }, previousRequestId, { timeout: 20_000 });
}

async function clickAction(page: Page, locator: ReturnType<Page["locator"]>) {
  const previous = await page.locator(".play-turn-prompt").getAttribute("data-request-id");
  await locator.click();
  await page.waitForTimeout(30);
  await waitForActionState(page, previous);
}

async function startPlaySession(page: Page, options: { botName: string; hands: number }) {
  await page.goto("/play");
  await expect(page.getByRole("heading", { name: /Play with bots/ })).toBeVisible();
  await page.getByRole("button", { name: `Add ${options.botName} seat` }).click();
  await expect(page.getByText("1 SELECTED", { exact: true })).toBeVisible();
  await page.getByLabel(/Max hands/).fill(String(options.hands));
  await page.getByRole("button", { name: /Take a seat/ }).click();
  await expect(page).toHaveURL(/\/play\/\d+$/);
  await expect(page.locator(".table-stage")).toBeVisible({ timeout: 20_000 });
}

test("play entry points, setup, live privacy, betting, automatic next hand, and completion", async ({ page }) => {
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

  await page.getByRole("button", { name: "Add Calling Station seat" }).click();
  await expect(page.locator(".play-seat-chip", { hasText: "Calling Station A" })).toBeVisible();
  await page.getByLabel(/Max hands/).fill("2");
  await page.getByRole("button", { name: /Take a seat/ }).click();
  await expect(page).toHaveURL(/\/play\/\d+$/);
  const gameId = new URL(page.url()).pathname.split("/").pop()!;
  expect(gameId).toMatch(/^\d+$/);
  await expect(page.locator(".table-seat")).toHaveCount(2, { timeout: 20_000 });
  expect(await page.evaluate(id => sessionStorage.getItem(`poker-play-token:${id}`), gameId)).toBeTruthy();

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
  await expect(page.locator(".play-street-row")).toHaveCount(0);
  await expect(page.locator(".action-trail")).toHaveCount(0);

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
  await expect(page.locator(".play-hands .hand-row")).toHaveCount(1);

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

  await expect(page.locator(".detail-heading h1")).toHaveText("Hand 2", { timeout: 20_000 });
  await expect(page.locator('.table-stage[data-result="false"]')).toBeVisible({ timeout: 20_000 });
  await expect(page.getByRole("button", { name: "Fold", exact: true })).toBeVisible({ timeout: 20_000 });
  await page.getByRole("button", { name: "Fold", exact: true }).click();
  await expect(page.getByRole("heading", { name: "Session complete" })).toBeVisible({ timeout: 20_000 });
  await expect(page.locator(".play-hands .hand-row")).toHaveCount(2);
  const foldResult = playUpdates.find(update => update.state.result?.hand_number === "2");
  expect(foldResult?.state.result.hole_cards).toHaveLength(1);
  expect(foldResult?.state.result.hole_cards[0].player_id).toBe(foldResult?.state.human_player_id);
  await page.getByRole("link", { name: "View hands" }).click();
  await expect(page).toHaveURL(new RegExp(`/games/${gameId}$`));
  await expect(page.locator(".status")).toContainText(/completed/i, { timeout: 20_000 });
  await expect(page.locator(".hand-row")).toHaveCount(2);
});

test("play session token missing state and leaving mid-hand stops gracefully", async ({ page }) => {
  await page.goto("/play/999999");
  await expect(page.getByRole("heading", { name: "Play session not found in this browser" })).toBeVisible();
  await expect(page.getByRole("link", { name: "Play with bots" })).toBeVisible();
  await expect(page.getByRole("link", { name: "View completed hands" })).toBeVisible();

  await startPlaySession(page, { botName: "Calling Station", hands: 5 });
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
  await expect(page.getByRole("button", { name: /^Call 1$/ })).toBeVisible();
  await expect(page.locator(".table-seat", { hasText: "You" }).locator(".playing-card:not(.card-back)")).toHaveCount(2);
  await expect(page.locator(".table-seat", { hasText: "Calling Station A" }).locator(".playing-card.card-back")).toHaveCount(2);

  await bff.closeSocket();
  await expect(page.locator(".notice")).toContainText("Connection lost");
  await expect(page.locator(".notice")).toHaveCount(0, { timeout: 10_000 });
  await expect(page.getByRole("button", { name: /^Call 1$/ })).toBeVisible();
  const subscribeCalls = bff.requests.filter(request => request.type === "play.subscribe");
  expect(subscribeCalls.length).toBeGreaterThanOrEqual(2);
  expect(subscribeCalls.every(request => request.payload.token === "test-token")).toBe(true);
});
