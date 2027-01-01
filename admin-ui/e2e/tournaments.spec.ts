import { expect, test } from "@playwright/test";

test("tournaments navigation, default field, Swiss rounds, and completed standings", async ({ page }) => {
  await page.goto("/matches");
  const header = page.locator("header");
  const navLinks = header.locator("nav a");
  await expect(navLinks).toHaveText(["Matches", "Bots", "Tournaments", "Play", "+ New match"]);

  await header.getByRole("link", { name: "Tournaments", exact: true }).click();
  await expect(page).toHaveURL(/\/tournaments$/);
  await expect(page.getByRole("heading", { name: /Tournaments/ })).toBeVisible();

  await expect(page.locator(".selected-count")).toHaveText("4 SELECTED");
  await expect(page.locator(".bot-card", { hasText: "Calling Station" }).locator(".bot-card-controls strong")).toHaveText("2");
  await expect(page.locator(".bot-card", { hasText: "Aggressive 70" }).locator(".bot-card-controls strong")).toHaveText("2");
  await expect(page.getByLabel(/Tournament type/)).toHaveValue("swiss");
  await expect(page.getByLabel(/Number of rounds/)).toHaveValue("3");
  await expect(page.locator(".review-line", { hasText: "Format" })).toContainText("Heads-up");
  await expect(page.locator(".review-line", { hasText: "Type" })).toContainText("Swiss");
  await expect(page.locator(".review-line", { hasText: "Games per round" })).toContainText("2");
  await expect(page.locator(".review-line", { hasText: "Blinds" })).toContainText("0.5 BB / 1 BB");

  await page.getByLabel(/Number of rounds/).fill("1");
  await page.getByRole("button", { name: /Start tournament/ }).click();
  await expect(page).toHaveURL(/\/tournaments\/\d+$/);
  const tournamentId = new URL(page.url()).pathname.split("/").pop()!;
  await expect(page.getByRole("heading", { name: `Tournament ${tournamentId}` })).toBeVisible();
  await expect(page.locator(".tournament-standing")).toHaveCount(4);

  await expect(page.locator(".detail-heading .status")).toContainText(/completed/i, { timeout: 60_000 });
  await expect(page.locator(".tournament-round")).toHaveCount(1);
  await expect(page.locator(".tournament-pairing")).toHaveCount(2);
  await expect(page.locator(".tournament-pairing .tournament-result")).toHaveText([/beat|Draw/, /beat|Draw/]);
  await expect(page.locator(".tournament-pairing a", { hasText: "View game" })).toHaveCount(2);
  await expect(page.locator(".metric").filter({ hasText: "ROUNDS COMPLETE" })).toContainText(/1\s*\/\s*1/);
  await expect(page.locator(".metric").filter({ hasText: "GAMES COMPLETE" })).toContainText(/2\s*\/\s*2/);

  const points = await page.locator(".tournament-standing-stats span:first-child strong").allTextContents();
  expect(points.reduce((sum, value) => sum + Number(value), 0)).toBe(2);

  await page.goto("/tournaments");
  await expect(page.locator(".tournament-row").first()).toContainText(`#${tournamentId}`);
  await expect(page.locator(".tournament-row").first()).toContainText("Swiss · Heads-up");
});

test("odd field receives a bye each round and avoids a rematch", async ({ page }) => {
  await page.goto("/tournaments");
  await expect(page.locator(".selected-count")).toHaveText("4 SELECTED");
  await page.getByRole("button", { name: "Remove Calling Station seat" }).click();
  await expect(page.locator(".selected-count")).toHaveText("3 SELECTED");
  await page.getByLabel(/Number of rounds/).fill("2");
  await page.getByRole("button", { name: /Start tournament/ }).click();
  await expect(page).toHaveURL(/\/tournaments\/\d+$/);
  await expect(page.locator(".detail-heading .status")).toContainText(/completed/i, { timeout: 60_000 });
  await expect(page.locator(".tournament-round")).toHaveCount(2);
  await expect(page.locator(".tournament-pairing")).toHaveCount(4);
  await expect(page.locator(".tournament-pairing .tournament-board")).toHaveText(["BOARD 1", "BYE", "BOARD 1", "BYE"]);
  const roundGames = await page.locator(".tournament-round").evaluateAll(rounds => rounds.map(round => Array.from(round.querySelectorAll(".tournament-pairing"))
    .filter(row => row.querySelector(".tournament-board")?.textContent?.trim() !== "BYE")
    .map(row => Array.from(row.querySelectorAll(".tournament-player strong")).map(name => name.textContent?.trim() ?? "").sort())));
  expect(roundGames[0][0]).not.toEqual(roundGames[1][0]);
  const byes = await page.locator(".tournament-pairing").evaluateAll(rows => rows.filter(row => row.querySelector(".tournament-board")?.textContent?.trim() === "BYE").map(row => row.querySelector(".tournament-player strong")?.textContent?.trim()));
  expect(byes[0]).not.toBe(byes[1]);
  const points = await page.locator(".tournament-standing-stats span:first-child strong").allTextContents();
  expect(points.reduce((sum, value) => sum + Number(value), 0)).toBe(4);
});
