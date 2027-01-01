import { expect, test } from "@playwright/test";
import { installMockBff, makeFoldHand, makeShowdownHand, mockBots, mockGame, mockParticipants, type MockHand } from "./mock-backend";

test("replays steps, streets, hands, and guards keyboard input", async ({ page }) => {
  const hand1 = makeShowdownHand(1, { board: ["As", "Kd", "Qc", "4h", "8s"], withPrivateFields: true });
  const hand2 = makeShowdownHand(2, { board: ["2s", "3h", "4d", "5c", "6s"], withPrivateFields: true });
  const bff = await installMockBff(page, {
    game: mockGame({ status: "completed", completed_hands: 2, requested_hands: 2 }),
    participants: mockParticipants(),
    bots: mockBots(),
    hands: [hand1, hand2],
  });

  await page.goto("/games/1?hand=1&step=0");
  await expect(page.locator(".table-stage")).toBeVisible();
  await expect(page.locator(".hand-row.active .hand-number")).toHaveText("001");
  await expect(page.locator(".viewer-stage-header .eyebrow")).toHaveText("HAND 001");
  await expect(page.locator("[data-testid='hand-uuid']")).toHaveText(`UUID ${String(hand1.summary.uuid)}`);
  await expect(page.locator(".hand-row[data-hand-number='1']")).toHaveAttribute("data-hand-uuid", String(hand1.summary.uuid));
  await expect(page.locator(".step-readout strong")).toHaveText("Step 1 / 13");
  await expect(page.locator(".step-readout small")).toHaveText("Preflop");
  await expect(page.locator(".board-row .card-empty")).toHaveCount(5);
  await expect(page.locator(".table-seat")).toHaveCount(2);
  await expect(page.locator('.table-seat[data-player-id="101"]')).toContainText("Calling Station A");
  await expect(page.locator("[data-testid='table-callout']")).toHaveCount(0);
  await expect(page.locator(".table-stage")).not.toContainText("small blind");
  await expect(page.locator(".replay-controls")).not.toContainText("small blind");
  await expect(page.locator("[data-testid='table-pot']")).toHaveText("0 BB");
  const boardAndPotPositions = async () => ({
    board: await page.locator(".board-row").evaluate(node => Math.round(node.getBoundingClientRect().top)),
    pot: await page.locator("[data-testid='table-pot']").evaluate(node => Math.round(node.getBoundingClientRect().top)),
  });
  const preflopPositions = await boardAndPotPositions();
  await expect(page.locator("[data-testid='seat-bet-101']")).toHaveAttribute("data-bet-amount", "1");
  await expect(page.locator("[data-testid='seat-bet-102']")).toHaveAttribute("data-bet-amount", "2");
  await expect(page.locator("[data-testid='seat-bet-101'] .chip-amount")).toHaveText("0.5 BB");
  await expect(page.locator("[data-testid='seat-bet-102'] .chip-amount")).toHaveText("1 BB");
  await expect(page.locator(".trail-item.active small")).toHaveText("Pot 0 BB");
  const betGaps = await page.locator("[data-testid^='seat-bet-']").evaluateAll(bets =>
    bets.map(bet => {
      const seat = bet.closest(".table-seat")!.getBoundingClientRect();
      const rect = bet.getBoundingClientRect();
      return rect.top >= seat.bottom ? rect.top - seat.bottom : seat.top - rect.bottom;
    }),
  );
  expect(betGaps.every(gap => gap > 0)).toBe(true);
  const topBetBottom = await page.locator("[data-testid='seat-bet-101']").evaluate(node => node.getBoundingClientRect().bottom);
  const boardTop = await page.locator(".board-row").evaluate(node => node.getBoundingClientRect().top);
  expect(topBetBottom).toBeLessThan(boardTop);
  const cardBetOverlaps = await page.locator(".table-seat").evaluateAll(seats => seats.map(seat => {
    const cards = seat.querySelector(".seat-cards")!.getBoundingClientRect();
    const bet = seat.querySelector(".seat-bet")!.getBoundingClientRect();
    return !(cards.right <= bet.left || bet.right <= cards.left || cards.bottom <= bet.top || bet.bottom <= cards.top);
  }));
  expect(cardBetOverlaps.every(overlap => !overlap)).toBe(true);
  await expect(page.locator("[data-testid='hole-cards-101']").getByRole("img", { name: "Queen of spades" })).toBeVisible();
  await expect(page.locator("[data-testid='hole-cards-102']").getByRole("img", { name: "Jack of diamonds" })).toBeVisible();
  const boardCardSize = await page.locator(".board-row .playing-card").first().evaluate(node => {
    const rect = node.getBoundingClientRect();
    return { width: rect.width, height: rect.height };
  });
  const seatCardSize = await page.locator("[data-testid='hole-cards-101'] .playing-card").first().evaluate(node => {
    const rect = node.getBoundingClientRect();
    return { width: rect.width, height: rect.height };
  });
  expect(seatCardSize).toEqual(boardCardSize);
  await expect(page.locator('.table-seat[data-player-id="101"] .seat-info')).not.toContainText("D");
  await expect(page.locator('.table-seat[data-player-id="101"] .seat-info')).toContainText("SB");
  await expect(page.locator('.table-seat[data-player-id="101"] .seat-info')).toContainText("BB");
  const seatLayout = await page.locator('.table-seat[data-player-id="101"]').evaluate(seat => {
    const box = seat.querySelector(".seat-box")!.getBoundingClientRect();
    const identity = seat.querySelector(".seat-identity")!.getBoundingClientRect();
    const info = seat.querySelector(".seat-info")!.getBoundingClientRect();
    const stack = seat.querySelector(".seat-stack")!.getBoundingClientRect();
    const markers = seat.querySelector(".seat-markers")!.getBoundingClientRect();
    const cards = seat.querySelector(".seat-cards")!.getBoundingClientRect();
    const dealer = seat.querySelector(".dealer-marker")!.getBoundingClientRect();
    const bet = seat.querySelector(".seat-bet")?.getBoundingClientRect();
    const overlaps = (left: DOMRect, right: DOMRect) => !(left.right <= right.left || right.right <= left.left || left.bottom <= right.top || right.bottom <= left.top);
    return {
      cardsVisibleAboveBox: (box.top - cards.top) / cards.height,
      cardsOverlapBoxBy: (cards.bottom - box.top) / cards.height,
      dealerBelowBox: dealer.top >= box.bottom,
      dealerClearOfCards: !overlaps(dealer, cards),
      dealerClearOfBet: bet ? !overlaps(dealer, bet) : true,
      dealerInsideInfo: seat.querySelector(".seat-info")!.contains(seat.querySelector(".dealer-marker")),
      infoAlignedLeft: [info, stack, markers].every(rect => Math.abs(rect.left - identity.left) <= 1),
    };
  });
  expect(seatLayout.cardsVisibleAboveBox).toBeGreaterThan(0.75);
  expect(seatLayout.cardsVisibleAboveBox).toBeLessThan(0.85);
  expect(seatLayout.cardsOverlapBoxBy).toBeGreaterThan(0.15);
  expect(seatLayout.cardsOverlapBoxBy).toBeLessThan(0.25);
  expect(seatLayout.dealerBelowBox).toBe(true);
  expect(seatLayout.dealerClearOfCards).toBe(true);
  expect(seatLayout.dealerClearOfBet).toBe(true);
  expect(seatLayout.dealerInsideInfo).toBe(false);
  expect(seatLayout.infoAlignedLeft).toBe(true);
  const cardLayer = await page.locator("[data-testid='hole-cards-101']").evaluate(node => Number(getComputedStyle(node).zIndex));
  const betLayer = await page.locator("[data-testid='seat-bet-101']").evaluate(node => Number(getComputedStyle(node).zIndex));
  expect(cardLayer).toBeGreaterThan(betLayer);
  const suitCards = await page.locator("[data-testid^='hole-cards-'] .playing-card").evaluateAll(cards =>
    cards.map(card => ({
      suit: [...card.classList].find(name => name.startsWith("suit-")),
      color: getComputedStyle(card).color,
      background: getComputedStyle(card).backgroundColor,
    })),
  );
  expect(suitCards.map(card => card.suit).sort()).toEqual(["suit-c", "suit-d", "suit-h", "suit-s"]);
  expect(new Set(suitCards.map(card => card.background)).size).toBe(4);
  expect(new Set(suitCards.map(card => card.color)).size).toBe(1);
  const liveRegion = page.locator(".sr-only[aria-live='polite']");
  await expect(liveRegion).toContainText("Hand 1, step 1 of 13, Preflop");

  await page.keyboard.press("ArrowRight");
  await expect(page.locator(".step-readout strong")).toHaveText("Step 2 / 13");
  await expect(page.locator("[data-testid='table-callout']")).toHaveCount(0);
  await expect(page.locator(".trail-item.active strong")).toHaveText("Call");
  await expect(page.locator(".action-trail")).not.toContainText("Calling Station A calls 1");
  await expect(page.locator("[data-testid='table-pot']")).toHaveText("0 BB");
  await expect(page.locator("[data-testid='seat-bet-101']")).toHaveAttribute("data-bet-amount", "2");
  await expect(page.locator("[data-testid='seat-bet-102']")).toHaveAttribute("data-bet-amount", "2");
  await expect(page.locator("[data-testid='seat-bet-101'] .chip-amount")).toHaveText("1 BB");
  await expect(page.locator("[data-testid='seat-bet-102'] .chip-amount")).toHaveText("1 BB");
  await expect(page.locator(".trail-item.active small")).toHaveText("Pot 0 BB · bets 2 BB");
  expect(await boardAndPotPositions()).toEqual(preflopPositions);
  await expect(liveRegion).toContainText("Hand 1, step 2 of 13, Preflop");
  await page.keyboard.press("ArrowLeft");
  await expect(page.locator(".step-readout strong")).toHaveText("Step 1 / 13");

  await page.keyboard.press("Shift+ArrowRight");
  await expect(page.locator(".step-readout strong")).toHaveText("Step 4 / 13");
  await expect(page.locator(".step-readout small")).toHaveText("Flop");
  await expect(page.locator(".board-row .playing-card:not(.card-empty)")).toHaveCount(3);
  await expect(page.locator("[data-testid='table-pot']")).toHaveText("2 BB");
  await expect(page.locator(".trail-item.active small")).toHaveText("Pot 2 BB");
  await expect(page.locator(".seat-bet")).toHaveCount(0);
  await expect(page.locator("[data-testid='table-callout']")).toHaveCount(0);
  expect(await boardAndPotPositions()).toEqual(preflopPositions);
  await page.keyboard.press("Shift+ArrowLeft");
  await expect(page.locator(".step-readout strong")).toHaveText("Step 1 / 13");

  await page.getByRole("button", { name: "Next street" }).click();
  await expect(page.locator(".step-readout strong")).toHaveText("Step 4 / 13");
  await page.getByRole("button", { name: "Next street" }).click();
  await expect(page.locator(".step-readout strong")).toHaveText("Step 7 / 13");
  await page.getByRole("button", { name: "Next street" }).click();
  await expect(page.locator(".step-readout strong")).toHaveText("Step 10 / 13");
  await page.getByRole("button", { name: "Next street" }).click();
  await expect(page.locator(".step-readout strong")).toHaveText("Step 13 / 13");
  await expect(page.locator(".step-readout small")).toHaveText("Result");
  await expect(page.locator('.table-stage[data-result="true"]')).toBeVisible();
  await expect(page.locator(".table-awards")).toHaveCount(0);
  await expect(page.locator(".table-center")).not.toContainText("POT 1");
  await expect(page.locator("[data-testid='seat-award-102']")).toBeVisible();
  await expect(page.locator("[data-testid='seat-award-102']")).toHaveAttribute("data-award-amount", "4");
  await expect(page.locator("[data-testid='seat-award-102'] .chip-amount")).toHaveText("2 BB");
  await expect(page.locator("[data-testid='table-callout']")).toContainText("2 BB");
  await expect(page.locator(".trail-item.active small")).toContainText("2 BB pot");
  await expect(page.locator(".board-row .playing-card:not(.card-empty)")).toHaveCount(5);
  await expect(page.getByRole("button", { name: "Next street" })).toBeDisabled();
  await page.getByRole("button", { name: "Previous street" }).click();
  await expect(page.locator(".step-readout strong")).toHaveText("Step 10 / 13");
  await page.getByRole("tab", { name: "Preflop" }).click();
  await expect(page.locator(".step-readout strong")).toHaveText("Step 1 / 13");

  await page.getByRole("tab", { name: "Result" }).click();
  await expect(page.locator(".step-readout strong")).toHaveText("Step 13 / 13");
  await page.getByRole("button", { name: "Previous action or board step" }).click();
  await expect(page.locator(".step-readout strong")).toHaveText("Step 12 / 13");
  await expect(page.locator('.table-stage[data-result="false"]')).toBeVisible();

  await page.keyboard.press("ArrowDown");
  await expect(page.locator(".hand-row.active .hand-number")).toHaveText("002");
  await expect(page.locator(".viewer-stage-header .eyebrow")).toHaveText("HAND 002");
  await expect(page.locator("[data-testid='hand-uuid']")).toHaveText(`UUID ${String(hand2.summary.uuid)}`);
  await expect(page.locator(".step-readout strong")).toHaveText("Step 1 / 13");
  await expect(page).toHaveURL(/hand=2/);
  await page.getByRole("tab", { name: "Result" }).click();
  await expect(page.locator(".board-row .playing-card:not(.card-empty)")).toHaveCount(5);
  await expect(page.getByRole("img", { name: "Two of spades" })).toBeVisible();

  await page.keyboard.press("ArrowDown");
  await expect(page.locator(".hand-row.active .hand-number")).toHaveText("002");
  await page.keyboard.press("ArrowUp");
  await expect(page.locator(".hand-row.active .hand-number")).toHaveText("001");
  await page.keyboard.press("ArrowUp");
  await expect(page.locator(".hand-row.active .hand-number")).toHaveText("001");

  const beforeGuard = await page.locator(".step-readout strong").textContent();
  await page.evaluate(() => {
    const input = document.createElement("input");
    input.id = "keyboard-guard";
    document.body.appendChild(input);
    input.focus();
  });
  await page.keyboard.press("ArrowRight");
  await expect(page.locator(".step-readout strong")).toHaveText(beforeGuard ?? "");
  await page.locator("#keyboard-guard").blur();
  await page.evaluate(() => document.getElementById("keyboard-guard")?.remove());
  await page.keyboard.press("Control+ArrowRight");
  await expect(page.locator(".step-readout strong")).toHaveText(beforeGuard ?? "");
  await page.keyboard.press("ArrowRight");
  await expect(page.locator(".step-readout strong")).not.toHaveText(beforeGuard ?? "");

  await page.locator(".hand-row[data-hand-number='1']").focus();
  await page.keyboard.press("End");
  await expect(page.locator(".hand-row.active .hand-number")).toHaveText("002");
  await page.keyboard.press("Home");
  await expect(page.locator(".hand-row.active .hand-number")).toHaveText("001");

  const bodyText = await page.locator("body").innerText();
  expect(bodyText).not.toContain("dealt");
  expect(bodyText).not.toContain("hole_cards");
  await expect(page.locator("[data-testid='hole-cards-101']").getByRole("img", { name: "Queen of hearts" })).toBeVisible();
  await expect(page.locator("[data-testid='hole-cards-102']").getByRole("img", { name: "Jack of clubs" })).toBeVisible();
  const html = await page.content();
  expect(html).not.toContain("hole_cards");
  const subscribe = bff.requests.find(request => request.type === "games.subscribe");
  expect(subscribe?.payload.include_hands).toBe(false);
});

test("paginates sessions over 100 hands and crosses page boundaries", async ({ page }) => {
  const hands = Array.from({ length: 125 }, (_, index) => makeShowdownHand(index + 1));
  const bff = await installMockBff(page, {
    game: mockGame({ status: "completed", completed_hands: 125, requested_hands: 125 }),
    participants: mockParticipants(),
    bots: mockBots(),
    hands,
  });

  await page.goto("/games/1/hands/50");
  await expect(page).toHaveURL(/\/games\/1\?hand=50&step=0$/);
  await expect(page.locator(".table-stage")).toBeVisible();
  await expect(page.locator(".hand-row")).toHaveCount(100);
  await expect(page.locator(".hand-row.active .hand-number")).toHaveText("050");
  await expect(page.locator(".viewer-stage-header .eyebrow")).toHaveText("HAND 050");
  await expect(page.getByRole("button", { name: "Jump to newest hand" })).toBeVisible();
  const initialList = bff.requests.find(request => request.type === "hands.list");
  expect(initialList?.payload).toMatchObject({ game_id: "1", limit: 50, before_hand_number: 51 });
  const prefetched = bff.requests.find(request => request.type === "hands.list" && request.payload.after_hand_number === 50);
  expect(prefetched?.payload.limit).toBe(50);

  await page.keyboard.press("ArrowDown");
  await expect(page.locator(".hand-row.active .hand-number")).toHaveText("051");
  await expect(page.locator(".viewer-stage-header .eyebrow")).toHaveText("HAND 051");
  await expect(page.locator(".hand-row")).toHaveCount(100);
  await expect(page).toHaveURL(/hand=51/);

  await page.getByRole("button", { name: "Jump to newest hand" }).click();
  await expect(page.locator(".hand-row.active .hand-number")).toHaveText("125");
  await expect(page.locator(".viewer-stage-header .eyebrow")).toHaveText("HAND 125");
  await expect(page.locator(".hand-row")).toHaveCount(50);
  await expect(page.locator(".hand-row").first().locator(".hand-number")).toHaveText("076");
  await expect(page.locator(".hand-row").last().locator(".hand-number")).toHaveText("125");
  await expect(page.getByRole("button", { name: "Load older hands" })).toBeVisible();

  await page.getByRole("button", { name: "Load older hands" }).click();
  await expect(page.locator(".hand-row")).toHaveCount(100);
  await expect(page.locator(".hand-row").first().locator(".hand-number")).toHaveText("026");
  await page.getByRole("button", { name: "Load older hands" }).click();
  await expect(page.locator(".hand-row")).toHaveCount(125);
  await expect(page.locator(".hand-row").first().locator(".hand-number")).toHaveText("001");
  await expect(page.getByRole("button", { name: "Load older hands" })).toHaveCount(0);
  await expect(page.locator(".hand-row.active .hand-number")).toHaveText("125");

  const numbers = await page.locator(".hand-row").evaluateAll(rows => rows.map(row => Number(row.getAttribute("data-hand-number"))));
  expect(numbers).toEqual(Array.from({ length: 125 }, (_, index) => index + 1));
  for (const request of bff.requests.filter(item => item.type === "hands.list")) {
    expect(Number(request.payload.limit)).toBeLessThanOrEqual(100);
  }
});

test("live hand updates append without changing selection and waiting games reveal the first hand", async ({ page }) => {
  const existing = makeFoldHand(1);
  const bff = await installMockBff(page, {
    game: mockGame({ status: "running", completed_hands: 1, requested_hands: 10, finished_at: null }),
    participants: mockParticipants().map(participant => ({ ...participant, final_stack: null, chip_delta: null })),
    bots: mockBots(),
    hands: [existing],
    partial: true,
  });

  await page.goto("/games/1?hand=1&step=0");
  await expect(page.locator(".table-stage")).toBeVisible();
  await expect(page.locator(".step-readout strong")).toHaveText("Step 1 / 3");
  await page.keyboard.press("ArrowRight");
  await expect(page.locator(".step-readout strong")).toHaveText("Step 2 / 3");
  await expect(page.locator(".waiting-note")).toContainText("Waiting for the next hand");

  const liveHand = makeShowdownHand(2);
  await bff.emitHandCompleted(liveHand);
  await expect(page.locator(".hand-row")).toHaveCount(2);
  await expect(page.locator(".hand-row.active .hand-number")).toHaveText("001");
  await expect(page.locator(".step-readout strong")).toHaveText("Step 2 / 3");
  await expect(page.locator(".viewer-stage-header .eyebrow")).toHaveText("HAND 001");
  await expect(page.locator(".hand-row[data-hand-number='2']")).toBeVisible();
  await page.locator(".hand-row[data-hand-number='2']").click();
  await expect(page.locator(".hand-row.active .hand-number")).toHaveText("002");
  await expect(page.locator(".step-readout strong")).toHaveText("Step 1 / 13");
});

test("reconnects, re-subscribes, and preserves the selected hand and step", async ({ page }) => {
  const bff = await installMockBff(page, {
    game: mockGame({ status: "running", completed_hands: 1, requested_hands: 10, finished_at: null }),
    participants: mockParticipants().map(participant => ({ ...participant, final_stack: null, chip_delta: null })),
    bots: mockBots(),
    hands: [makeFoldHand(1)],
    partial: true,
  });

  await page.goto("/games/1?hand=1&step=0");
  await expect(page.locator(".table-stage")).toBeVisible();
  await page.keyboard.press("ArrowRight");
  await expect(page.locator(".step-readout strong")).toHaveText("Step 2 / 3");
  bff.addHand(makeShowdownHand(2));
  await bff.closeSocket();
  await expect.poll(() => bff.requests.filter(request => request.type === "games.subscribe").length, { timeout: 6_000 }).toBeGreaterThanOrEqual(2);
  await expect(page.locator(".hand-row.active .hand-number")).toHaveText("001");
  await expect(page.locator(".step-readout strong")).toHaveText("Step 2 / 3");
  await expect(page.locator(".hand-row")).toHaveCount(2);
  const subscriptions = bff.requests.filter(request => request.type === "games.subscribe");
  expect(subscriptions[subscriptions.length - 1].payload.include_hands).toBe(false);

  await page.locator(".hand-row[data-hand-number='2']").click();
  await expect(page.locator(".hand-row.active .hand-number")).toHaveText("002");
  await expect(page.locator(".step-readout strong")).toHaveText("Step 1 / 13");
});

test("shows a waiting state for an empty running game and shows the first completed hand", async ({ page }) => {
  const bff = await installMockBff(page, {
    game: mockGame({ status: "running", completed_hands: 0, requested_hands: 10, finished_at: null }),
    participants: mockParticipants().map(participant => ({ ...participant, final_stack: null, chip_delta: null })),
    bots: mockBots(),
    hands: [],
    partial: true,
  });
  await page.goto("/games/1");
  await expect(page.locator(".empty")).toContainText("Waiting for the first hand");
  await expect(page.locator(".table-stage")).toHaveCount(0);
  await bff.emitHandCompleted(makeFoldHand(1));
  await expect(page.locator(".hand-row")).toHaveCount(1);
  await expect(page.locator(".hand-row.active .hand-number")).toHaveText("001");
  await expect(page.locator(".table-stage")).toBeVisible();
  await expect(page.locator(".step-readout strong")).toHaveText("Step 1 / 3");
});

test("shows explicit legacy empty state while keeping the shell visible", async ({ page }) => {
  await installMockBff(page, {
    game: mockGame({ status: "completed", completed_hands: 7, requested_hands: 7 }),
    participants: mockParticipants(),
    bots: mockBots(),
    hands: [],
  });
  await page.goto("/games/1");
  await expect(page.locator(".empty")).toContainText("Public hand records are unavailable for this legacy game.");
  await expect(page.locator(".table-stage")).toHaveCount(0);
  await expect(page.locator(".compact-roster .participant")).toHaveCount(2);
});

test("keeps the failure banner and completed hands for failed games", async ({ page }) => {
  await installMockBff(page, {
    game: mockGame({ status: "failed", failure: "Game execution failed. Check the BFF server log for details.", completed_hands: 1 }),
    participants: mockParticipants(),
    bots: mockBots(),
    hands: [makeFoldHand(1)],
  });
  await page.goto("/games/1");
  await expect(page.locator(".error")).toContainText("Game execution failed.");
  await expect(page.locator(".table-stage")).toBeVisible();
});

test("keeps the shell usable when hand listing fails and retries", async ({ page }) => {
  await installMockBff(page, {
    game: mockGame({ status: "completed", completed_hands: 1, requested_hands: 1 }),
    participants: mockParticipants(),
    bots: mockBots(),
    hands: [makeFoldHand(1)],
    failListTimes: 1,
  });
  await page.goto("/games/1");
  await expect(page.locator(".list-error .error")).toContainText("Could not list hands.");
  await expect(page.locator(".detail-heading h1")).toHaveText("Game 1");
  await page.getByRole("button", { name: "Retry hands" }).click();
  await expect(page.locator(".table-stage")).toBeVisible();
  await expect(page.locator(".hand-row")).toHaveCount(1);
});

test("renders deterministic fallback avatars for historical unregistered players", async ({ page }) => {
  const base = makeFoldHand(1);
  const detail = {
    ...base.detail,
    uuid: String(base.detail.uuid),
    starting_stacks: [
      { player_id: "101", seat: 0, stack: "100" },
      { player_id: "102", seat: 1, stack: "100" },
      { player_id: "999", seat: 2, stack: "100" },
    ],
    final_stacks: [
      { player_id: "101", seat: 0, stack: "99" },
      { player_id: "102", seat: 1, stack: "100" },
      { player_id: "999", seat: 2, stack: "101" },
    ],
    events: [
      { type: "hand_started", hand_id: "1", button: "101" },
      { type: "blind_posted", player_id: "101", amount: "1", big: false },
      { type: "blind_posted", player_id: "102", amount: "2", big: true },
      { type: "action", player_id: "101", action: "fold", paid: "0", total: null },
      { type: "player_folded", player_id: "101" },
      { type: "pot_awarded", amount: "3", winners: ["999"] },
      { type: "hand_completed", hand_id: "1" },
    ],
    awards: [{ amount: "3", winners: ["999"] }],
  };
  const historical: MockHand = {
    summary: {
      hand_number: 1,
      hand_id: "1",
      uuid: String(base.summary.uuid),
      button_player_id: "101",
      board: [],
      awards: [{ amount: "3", winners: ["999"] }],
      pot: "3",
      final_stacks: detail.final_stacks,
    },
    detail,
  };
  await installMockBff(page, {
    game: mockGame({ status: "completed", completed_hands: 1, requested_hands: 1 }),
    participants: [
      ...mockParticipants(),
      { player_id: "999", name: "Historical Grinder", seat: 2, starting_stack: "100", final_stack: "101", chip_delta: "1" },
    ],
    bots: mockBots(),
    hands: [historical],
  });
  await page.goto("/games/1?hand=1&step=0");
  await expect(page.locator(".table-stage")).toBeVisible();
  const rosterAvatar = page.locator(".compact-roster .participant", { hasText: "Historical Grinder" }).locator(".bot-avatar");
  const seatAvatar = page.locator('.table-seat[data-player-id="999"] .bot-avatar');
  const railAvatar = page.locator(".hand-row .bot-avatar").first();
  await expect(rosterAvatar).toBeVisible();
  await expect(seatAvatar).toBeVisible();
  await expect(railAvatar).toBeVisible();
  const rosterKey = await rosterAvatar.getAttribute("data-avatar-key");
  expect(rosterKey).toBeTruthy();
  expect(rosterKey).toContain("historical");
  await expect(rosterAvatar).toHaveAttribute("data-avatar-glyph", "H");
  expect(await seatAvatar.getAttribute("data-avatar-key")).toBe(rosterKey);
  expect(await railAvatar.getAttribute("data-avatar-key")).toBe(rosterKey);

  await page.getByRole("tab", { name: "Result" }).click();
  await expect(page.locator('.table-seat[data-player-id="999"] .winner-status')).toHaveText("WINNER");
  await expect(page.locator("[data-testid='seat-award-999']")).toHaveAttribute("data-award-amount", "3");
  await expect(page.locator("[data-testid='seat-award-999'] .chip-amount")).toHaveText("1.5 BB");
  expect(await seatAvatar.getAttribute("data-avatar-key")).toBe(rosterKey);
});

test("shows amounts in big blinds and sorts the hand rail by pot size", async ({ page }) => {
  const hand1 = makeShowdownHand(1);
  const hand2 = makeShowdownHand(2);
  const hand3 = makeShowdownHand(3);
  hand1.summary.pot = "4";
  hand2.summary.pot = "40";
  hand3.summary.pot = "12";
  await installMockBff(page, {
    game: mockGame({ status: "completed", completed_hands: 3, requested_hands: 3 }),
    participants: mockParticipants(),
    bots: mockBots(),
    hands: [hand1, hand2, hand3],
  });

  await page.goto("/games/1?hand=2&step=0");
  await expect(page.locator("[data-testid='seat-stack-101']")).toHaveText("49.5 BB");
  await expect(page.locator("[data-testid='seat-stack-102']")).toHaveText("49 BB");
  await expect(page.locator(".metric", { hasText: "STARTING STACK" })).toContainText("50 BB");
  await expect(page.locator(".metric", { hasText: "BLINDS" })).toContainText("0.5 BB / 1 BB");
  await expect(page.locator(".compact-roster .participant").first()).toContainText("50 BB");
  await expect(page.locator(".compact-roster .delta").first()).toHaveText("0 BB");
  await expect(page.getByRole("button", { name: "Pot size" })).toHaveClass(/active/);
  await expect(page.locator(".hand-row .hand-number")).toHaveText(["002", "003", "001"]);
  await expect(page.locator(".hand-row .hand-pot")).toHaveText(["20 BB", "6 BB", "2 BB"]);
  await expect(page.locator(".hand-rail")).not.toContainText("CHIPS");
  await expect(page.locator(".hand-row.active .hand-number")).toHaveText("002");

  await page.getByRole("button", { name: "Hand #" }).click();
  await expect(page.locator(".hand-row .hand-number")).toHaveText(["001", "002", "003"]);

  await page.getByRole("button", { name: "Pot size" }).click();
  await expect(page.locator(".hand-row .hand-number")).toHaveText(["002", "003", "001"]);
});
