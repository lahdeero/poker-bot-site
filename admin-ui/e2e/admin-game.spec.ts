import { expect, test } from "@playwright/test";

test("starts a match and displays completed public hand history", async ({ page }) => {
  await page.goto("/games/new");
  await expect(page.getByRole("heading", { name: /Set the table/ })).toBeVisible();

  const addSeat = page.getByRole("button", { name: "Add Calling Station seat" });
  await expect(addSeat).toBeEnabled();
  await addSeat.click();
  await expect(addSeat).toBeEnabled();
  await addSeat.click();
  await expect(addSeat).toBeDisabled();
  await expect(page.getByText("2 SELECTED", { exact: true })).toBeVisible();

  await page.getByLabel(/Max hands to play/).fill("2");
  await page.getByLabel(/Seed/).fill("42");
  await page.getByRole("button", { name: /Start match with 1 game/ }).click();

  await expect(page).toHaveURL(/\/games\/\d+$/);
  const gameId = page.url().split("/").pop();
  expect(gameId).toMatch(/^\d+$/);
  await expect(page.locator(".status")).toContainText(/completed/i, { timeout: 20_000 });

  await expect(page.locator(".metric").filter({ hasText: "HANDS PLAYED" })).toContainText(/2\s*\/\s*2/);
  await expect(page.locator(".hand-row")).toHaveCount(2);

  await page.locator(".hand-row").first().click();
  const handDetail = page.locator(".hand-detail");
  await expect(handDetail.getByText(/^HAND \d+$/)).toBeVisible();
  await expect(handDetail.locator(".playing-card")).toHaveCount(5);
  await expect(handDetail.locator(".event-row").first()).toBeVisible();
  await expect(handDetail.getByText("POT AWARDS")).toBeVisible();
  await expect(handDetail.locator(".award-row")).not.toHaveCount(0);

  await page.locator("header").getByRole("link", { name: "Matches", exact: true }).click();
  await expect(page).toHaveURL(/\/games$/);
  await expect(page.locator(".game-row")).toHaveCount(0);
  const matchRow = page.locator(".match-row").first();
  await expect(matchRow).toContainText("1 GAME");
  await expect(matchRow.locator(".status")).toContainText(/completed/i);
  await matchRow.click();
  await expect(page).toHaveURL(/\/matches\/\d+$/);
  const results = page.locator(".match-results");
  await expect(results.getByRole("heading", { name: "Who won" })).toBeVisible();
  await expect(results).toContainText("1 of 1 game decided");
  const resultNames = await results.locator(".result-player strong").allTextContents();
  expect(resultNames.length).toBeGreaterThan(0);
  for (const name of resultNames) expect(name).toMatch(/^Calling Station [AB]$/);
  const gameRow = page.locator(".game-row", { hasText: `#${gameId}` });
  await expect(gameRow).toBeVisible();
  await expect(gameRow.locator(".status")).toContainText(/completed/i);
  await expect(gameRow.locator(".game-winner strong")).toHaveText(resultNames.join(" & "));
  await gameRow.click();
  await expect(page).toHaveURL(new RegExp(`/games/${gameId}$`));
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
  await page.getByLabel(/Seed/).fill("42");
  await page.getByRole("button", { name: /Start match with 1 game/ }).click();

  await expect(page).toHaveURL(/\/games\/\d+$/);
  await expect(page.locator(".status")).toContainText(/completed/i, { timeout: 20_000 });
  await expect(page.locator(".participant-name strong")).toContainText(["Calling Station A", "Aggressive 70 A"]);
});

test("shows one match and reveals its three games when clicked", async ({ page }) => {
  await page.goto("/games/new");
  const addSeat = page.getByRole("button", { name: "Add Calling Station seat" });
  await addSeat.click();
  await addSeat.click();

  await page.getByLabel(/Max hands to play/).fill("1");
  await page.getByLabel(/Number of games/).fill("3");
  await page.getByLabel(/Seed/).fill("77");
  await page.getByRole("button", { name: /Start match with 3 games/ }).click();

  await expect(page).toHaveURL(/\/games$/);
  await expect(page.locator(".game-row")).toHaveCount(0);
  const matchRow = page.locator(".match-row").filter({ has: page.locator(".match-games-count", { hasText: "3 GAMES" }) });
  await expect(matchRow).toHaveCount(1);
  await expect(matchRow.getByText("MATCH", { exact: true })).toBeVisible();
  await expect(matchRow.locator(".status")).toContainText(/completed/i, { timeout: 20_000 });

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
  const resultRows = results.locator(".result-row");
  await expect(resultRows).toHaveCount(expectedWins.size);
  for (const [name, wins] of expectedWins) {
    const row = resultRows.filter({ hasText: name });
    await expect(row).toHaveCount(1);
    await expect(row.locator(".result-wins strong")).toHaveText(String(wins));
  }

  await gameRows.first().click();
  await expect(page).toHaveURL(/\/games\/\d+$/);
  await expect(page.locator(".detail-heading h1")).toContainText(/^Game \d+$/);
  await expect(page.locator(".detail-heading .eyebrow")).toContainText(/MATCH #\d+ \/ GAME #\d+/);
});
