import { expect, test } from "@playwright/test";

test("starts a match, replays hands, and keeps shared avatars consistent", async ({ page }) => {
  await page.goto("/games/new");
  await expect(page.getByRole("heading", { name: /Set the table/ })).toBeVisible();

  const callingCard = page.locator(".bot-card", { hasText: "Calling Station" });
  const newPageAvatarKey = await callingCard.locator(".bot-avatar").getAttribute("data-avatar-key");
  expect(newPageAvatarKey).toBeTruthy();

  const addSeat = page.getByRole("button", { name: "Add Calling Station seat" });
  await expect(addSeat).toBeEnabled();
  await addSeat.click();
  await expect(addSeat).toBeEnabled();
  await addSeat.click();
  await expect(addSeat).toBeDisabled();
  await expect(page.getByText("2 SELECTED", { exact: true })).toBeVisible();

  await page.getByLabel(/Max hands to play/).fill("2");
  await page.getByLabel(/Number of games/).fill("1");
  await page.getByLabel(/Seed/).fill("42");
  await page.getByRole("button", { name: /Start match with 1 game/ }).click();

  await expect(page).toHaveURL(/\/games\/\d+(\?.*)?$/);
  const gameId = new URL(page.url()).pathname.split("/").pop();
  expect(gameId).toMatch(/^\d+$/);
  await expect(page.locator(".status")).toContainText(/completed/i, { timeout: 20_000 });

  await expect(page.locator(".metric").filter({ hasText: "HANDS PLAYED" })).toContainText(/2\s*\/\s*2/);
  await expect(page.locator(".hand-row")).toHaveCount(2);
  await expect(page.locator(".hand-row.active .hand-number")).toHaveText("001");
  await expect(page.locator(".viewer-stage-header .eyebrow")).toHaveText("HAND 001");
  const firstHandUuid = (await page.locator("[data-testid='hand-uuid']").textContent())?.replace(/^UUID /, "");
  expect(firstHandUuid).toMatch(/^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/);
  await expect(page.locator(".table-seat")).toHaveCount(2);
  await expect(page.locator(".table-seat .seat-cards .playing-card:not(.card-back)")).toHaveCount(4);
  await expect(page.locator(".board-row .playing-card")).toHaveCount(5);
  await expect(page.locator(".board-row .card-empty")).toHaveCount(5);
  await expect(page.locator(".step-readout strong")).toContainText("Step 1 /");
  await expect(page.locator(".keyboard-legend")).toContainText("↑/↓ Hand");

  const participantA = page.locator(".compact-roster .participant", { hasText: "Calling Station A" });
  const participantAvatarKey = await participantA.locator(".bot-avatar").getAttribute("data-avatar-key");
  expect(participantAvatarKey).toBe(newPageAvatarKey);
  const seatAvatarKey = await page.locator('.table-seat[data-player-id="101"] .bot-avatar').getAttribute("data-avatar-key");
  expect(seatAvatarKey).toBe(newPageAvatarKey);

  await page.getByRole("tab", { name: "Result" }).click();
  await expect(page.locator('.table-stage[data-result="true"]')).toBeVisible();
  await expect(page.locator(".table-awards")).toHaveCount(0);
  await expect(page.locator(".table-seat .winner-status").first()).toBeVisible();
  await expect(page.locator(".seat-award").first()).toBeVisible();
  const awardAvatar = page.locator(".table-seat:has(.winner-status) .bot-avatar").first();
  await expect(awardAvatar).toBeVisible();
  const awardKey = await awardAvatar.getAttribute("data-avatar-key");
  const participantKeys = await page.locator(".compact-roster .participant .bot-avatar").evaluateAll(elements => elements.map(element => element.getAttribute("data-avatar-key")));
  expect(participantKeys).toContain(awardKey);

  await page.keyboard.press("ArrowLeft");
  await expect(page.locator('.table-stage[data-result="false"]')).toBeVisible();
  await page.keyboard.press("ArrowRight");
  await expect(page.locator('.table-stage[data-result="true"]')).toBeVisible();

  await page.keyboard.press("ArrowDown");
  await expect(page.locator(".hand-row.active .hand-number")).toHaveText("002");
  await expect(page.locator(".viewer-stage-header .eyebrow")).toHaveText("HAND 002");
  await expect(page.locator("[data-testid='hand-uuid']")).not.toHaveText(`UUID ${firstHandUuid}`);
  await expect(page.locator(".step-readout strong")).toContainText("Step 1 /");
  await page.keyboard.press("ArrowUp");
  await expect(page.locator(".hand-row.active .hand-number")).toHaveText("001");

  await page.locator("header").getByRole("link", { name: "Matches", exact: true }).click();
  await expect(page).toHaveURL(/\/matches$/);
  await expect(page.locator(".game-row")).toHaveCount(0);
  const matchRow = page.locator(".match-row").first();
  await expect(matchRow).toContainText("1 GAME");
  await expect(matchRow.locator(".status")).toContainText(/completed/i);
  const matchRowPlayers = await matchRow.locator(".match-player-name strong").allTextContents();
  expect([...matchRowPlayers].sort()).toEqual(["Calling Station A", "Calling Station B"]);
  await expect(matchRow.locator(".match-player .bot-avatar")).toHaveCount(2);
  await expect(matchRow.locator(".match-player .bot-avatar").first()).toBeVisible();
  await matchRow.click();
  await expect(page).toHaveURL(/\/matches\/\d+$/);
  const results = page.locator(".match-results");
  await expect(results.getByRole("heading", { name: "Who won" })).toBeVisible();
  await expect(results).toContainText("1 of 1 game decided");
  const resultNames = await results.locator(".result-player strong").allTextContents();
  expect(resultNames).toHaveLength(2);
  expect([...resultNames].sort()).toEqual(["Calling Station A", "Calling Station B"]);
  const resultRows = results.locator(".result-row");
  await expect(resultRows).toHaveCount(2);
  await expect(resultRows.locator(".result-wins strong")).toHaveText(["1", "0"]);
  await expect(results.locator(".result-row .bot-avatar").first()).toBeVisible();
  expect(matchRowPlayers).toEqual(resultNames);
  const gameRow = page.locator(".game-row", { hasText: `#${gameId}` });
  await expect(gameRow).toBeVisible();
  await expect(gameRow.locator(".status")).toContainText(/completed/i);
  await expect(gameRow.locator(".game-winner strong")).toHaveText(resultNames[0]);
  await expect(gameRow.locator(".game-winner .bot-avatar").first()).toBeVisible();
  await page.getByRole("link", { name: "View hands" }).click();
  await expect(page).toHaveURL(/\/matches\/\d+\/hands$/);
  await expect(page.locator(".match-hand-row")).toHaveCount(2);
  await expect(page.locator(".match-hand-row .hand-pot").first()).toContainText("BB");
  await expect(page.locator(".match-hand-row").first()).not.toContainText("CHIPS");
  await expect(page.getByRole("button", { name: "Pot size" })).toHaveClass(/active/);
  await page.locator(".match-hand-row").first().click();
  await expect(page).toHaveURL(new RegExp(`/games/${gameId}\\?hand=\\d+&step=0$`));
  await expect(page.locator(".table-stage")).toBeVisible();
});

test("makes aggressive-70 available alongside calling-station", async ({ page }) => {
  await page.goto("/games/new");
  await expect(page.getByRole("heading", { name: /Set the table/ })).toBeVisible();

  const addCallingStation = page.getByRole("button", { name: "Add Calling Station seat" });
  const addAggressive70 = page.getByRole("button", { name: "Add Aggressive 70 seat" });
  await expect(addAggressive70).toBeEnabled();
  await addCallingStation.click();
  await addAggressive70.click();
  await expect(page.getByText("2 SELECTED", { exact: true })).toBeVisible();

  await page.getByLabel(/Max hands to play/).fill("2");
  await page.getByLabel(/Number of games/).fill("1");
  await page.getByLabel(/Seed/).fill("42");
  await page.getByRole("button", { name: /Start match with 1 game/ }).click();

  await expect(page).toHaveURL(/\/games\/\d+(\?.*)?$/);
  await expect(page.locator(".status")).toContainText(/completed/i, { timeout: 20_000 });
  await expect(page.locator(".participant-name strong")).toContainText(["Calling Station A", "Aggressive 70 A"]);
});

test("shows one match and reveals its three games when clicked", async ({ page }) => {
  await page.goto("/games/new");
  const addSeat = page.getByRole("button", { name: "Add Calling Station seat" });
  await addSeat.click();
  await addSeat.click();

  await page.getByLabel(/Max hands to play/).fill("1");
  await expect(page.getByLabel(/Number of games/)).toHaveValue("10");
  await page.getByLabel(/Number of games/).fill("3");
  await page.getByLabel(/Seed/).fill("77");
  await page.getByRole("button", { name: /Start match with 3 games/ }).click();

  await expect(page).toHaveURL(/\/matches$/);
  await expect(page.locator(".game-row")).toHaveCount(0);
  const matchRow = page.locator(".match-row").filter({ has: page.locator(".match-games-count", { hasText: "3 GAMES" }) });
  await expect(matchRow).toHaveCount(1);
  await expect(matchRow.getByText("MATCH", { exact: true })).toBeVisible();
  await expect(matchRow.locator(".status")).toContainText(/completed/i, { timeout: 20_000 });
  const matchRowPlayers = await matchRow.locator(".match-player-name strong").allTextContents();
  expect(matchRowPlayers).toHaveLength(2);
  await expect(matchRow.locator(".match-player .bot-avatar")).toHaveCount(2);

  await matchRow.click();
  await expect(page).toHaveURL(/\/matches\/\d+$/);
  await expect(page.locator(".detail-heading h1")).toContainText(/^Match \d+$/);
  await expect(page.locator(".detail-heading .status")).toContainText(/completed/i);
  const gameRows = page.locator(".game-row");
  await expect(gameRows).toHaveCount(3);
  await expect(gameRows.locator(".game-id .id-label")).toHaveText(["GAME", "GAME", "GAME"]);

  const results = page.locator(".match-results");
  await expect(results.getByRole("heading", { name: "Who won" })).toBeVisible();
  await expect(results).toContainText("3 of 3 games decided");
  const winnerNames = await gameRows.locator(".game-winner strong").allTextContents();
  expect(winnerNames).toHaveLength(3);
  for (const name of winnerNames) expect(name).toMatch(/^Calling Station [AB]$/);
  const expectedWins = new Map<string, number>();
  for (const name of winnerNames) expectedWins.set(name, (expectedWins.get(name) ?? 0) + 1);
  expect(matchRowPlayers).toEqual([...matchRowPlayers].sort((left, right) => (expectedWins.get(right) ?? 0) - (expectedWins.get(left) ?? 0) || left.localeCompare(right)));
  const resultRows = results.locator(".result-row");
  await expect(resultRows).toHaveCount(2);
  for (const name of ["Calling Station A", "Calling Station B"]) {
    const row = resultRows.filter({ hasText: name });
    await expect(row).toHaveCount(1);
    await expect(row.locator(".result-wins strong")).toHaveText(String(expectedWins.get(name) ?? 0));
  }

  await gameRows.first().click();
  await expect(page).toHaveURL(/\/games\/\d+(\?.*)?$/);
  await expect(page.locator(".detail-heading h1")).toContainText(/^Game \d+$/);
  await expect(page.locator(".detail-heading .breadcrumb")).toContainText(/MATCH #\d+$/);
  await expect(page.locator(".detail-heading .breadcrumb")).not.toContainText(/GAME #/);
  await expect(page.locator(".detail-heading .eyebrow")).toHaveCount(0);
});
