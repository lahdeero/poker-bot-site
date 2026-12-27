import { expect, test } from "@playwright/test";
import { installMockBff, mockGame, mockParticipants } from "./mock-backend";

const directoryBots = [
  { id: "calling-station-a", name: "Calling Station A", player_id: "101", bot_type: "type-calling", description: "Checks or calls with every hand." },
  { id: "aggressive-70-a", name: "Aggressive 70 A", player_id: "201", bot_type: "type-aggressive", description: "Loose-aggressive profile with value raises." },
  { id: "mystery-bot", name: "Mystery Bot", player_id: "301", bot_type: "type-mystery" },
];

const recentMatches = [19, 18, 17, 16, 15].map((matchId, index) => ({
  match_id: String(matchId),
  status: index === 0 ? "completed" : index === 1 ? "running" : index === 2 ? "stopped" : index === 3 ? "failed" : "completed",
  requested_games: index + 1,
  created_at: 1700000000 + (5 - index) * 100,
  finished_at: index === 1 ? null : 1700000100 + (5 - index) * 100,
  games: index + 1,
  wins: index === 0 ? 2 : index === 1 ? 0 : 1,
}));

test("lists bot cards and opens an accessible profile modal with recent matches", async ({ page }) => {
  await installMockBff(page, {
    game: mockGame(),
    participants: mockParticipants(),
    bots: directoryBots,
    botDetails: {
      "calling-station-a": {
        bot: directoryBots[0],
        stats: { games: 12, wins: 5 },
        recent_matches: recentMatches,
      },
    },
    hands: [],
  });

  await page.goto("/bots");
  await expect(page.locator("header nav a").nth(0)).toHaveText("Matches");
  await expect(page.locator("header nav a").nth(1)).toHaveText("Bots");
  await expect(page.getByRole("heading", { name: "Bots 03" })).toBeVisible();
  await expect(page.locator(".bot-profile-card")).toHaveCount(3);
  await expect(page.locator(".bot-profile-card").nth(0)).toContainText("Calling Station A");
  await expect(page.locator(".bot-profile-card").nth(0)).toContainText("Checks or calls with every hand.");
  await expect(page.locator(".bot-profile-card").nth(0).locator(".bot-avatar")).toBeVisible();
  await expect(page.locator(".bot-profile-card").nth(2)).toContainText("No description provided for this bot.");

  await page.getByRole("button", { name: "View Calling Station A details" }).click();
  const dialog = page.getByRole("dialog", { name: "Calling Station A" });
  await expect(dialog).toBeVisible();
  await expect(dialog.locator(".bot-modal-close")).toBeFocused();
  await expect(dialog).toContainText("Checks or calls with every hand.");
  await expect(dialog.locator(".bot-stat", { hasText: "GAMES PLAYED" })).toContainText("12");
  await expect(dialog.locator(".bot-stat", { hasText: "WINS" })).toContainText("5");
  await expect(dialog.getByRole("heading", { name: "Recent matches" })).toBeVisible();
  const recentLinks = dialog.locator(".bot-recent-row");
  await expect(recentLinks).toHaveCount(5);
  await expect(recentLinks.locator(".bot-recent-id strong")).toHaveText(["#19", "#18", "#17", "#16", "#15"]);
  await expect(recentLinks.nth(0)).toHaveAttribute("href", "/matches/19");
  await expect(recentLinks.nth(4)).toHaveAttribute("href", "/matches/15");
  await expect(recentLinks.nth(1)).toContainText("running");
  await expect(recentLinks.nth(0).locator(".bot-recent-record strong")).toHaveText("2 WINS");

  await page.keyboard.press("Escape");
  await expect(dialog).toBeHidden();

  await page.getByRole("button", { name: "View Calling Station A details" }).click();
  await expect(dialog).toBeVisible();
  await dialog.getByRole("button", { name: "Close bot details" }).click();
  await expect(dialog).toBeHidden();

  await page.getByRole("button", { name: "View Calling Station A details" }).click();
  await expect(dialog).toBeVisible();
  await page.locator(".modal-backdrop").click({ position: { x: 5, y: 5 } });
  await expect(dialog).toBeHidden();

  await page.getByRole("button", { name: "View Mystery Bot details" }).click();
  const missingDialog = page.getByRole("dialog", { name: "Mystery Bot" });
  await expect(missingDialog.getByRole("alert")).toContainText("Bot 'mystery-bot' is not registered.");
  await expect(missingDialog.getByRole("button", { name: "Try again" })).toBeVisible();
});

test("loads the bots directory and profile from the real BFF", async ({ page }) => {
  await page.goto("/bots");
  await expect(page.getByRole("heading", { name: "Bots 04" })).toBeVisible();
  const card = page.locator(".bot-profile-card", { hasText: "Calling Station A" });
  await expect(card).toContainText("Checks or calls with every hand and never raises.");
  await expect(card.locator(".bot-avatar")).toBeVisible();
  await card.click();

  const dialog = page.getByRole("dialog", { name: "Calling Station A" });
  await expect(dialog).toBeVisible();
  await expect(dialog).toContainText("Checks or calls with every hand and never raises.");
  await expect(dialog.locator(".bot-stat", { hasText: "GAMES PLAYED" })).toBeVisible();
  await expect(dialog.locator(".bot-stat", { hasText: "WINS" })).toBeVisible();
  await expect(dialog.getByRole("heading", { name: "Recent matches" })).toBeVisible();
  await dialog.getByRole("button", { name: "Close bot details" }).click();
  await expect(dialog).toBeHidden();
});
