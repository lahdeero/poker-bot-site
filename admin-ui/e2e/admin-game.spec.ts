import { expect, test } from "@playwright/test";

test("starts a game and displays completed public hand history", async ({ page }) => {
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

  await page.locator("header").getByRole("link", { name: "Games", exact: true }).click();
  await expect(page).toHaveURL(/\/games$/);
  const gameRow = page.locator(".game-row", { hasText: `#${gameId}` });
  await expect(gameRow).toBeVisible();
  await expect(gameRow.locator(".status")).toContainText(/completed/i);
});
