import { expect, test } from "@playwright/test";

const game = (id: number, status: string) => ({
  game_id: String(id),
  match_id: "1",
  status,
  requested_hands: 10,
  completed_hands: status === "completed" ? 10 : 5,
  created_at: 1000,
  finished_at: status === "completed" ? 2000 : null,
  stop_reason: null,
  winners: status === "completed" ? [{ player_id: "101", name: "Calling Station A" }] : [],
});

test("keeps matches visible during background updates", async ({ page }) => {
  let calls = 0;
  let socket: { send: (message: string) => void } | undefined;

  await page.addInitScript(() => {
    const state = window as unknown as { loadingAppearances: number };
    state.loadingAppearances = 0;
    new MutationObserver(() => {
      if (document.querySelector(".loading")) state.loadingAppearances += 1;
    }).observe(document, { childList: true, subtree: true });
  });

  await page.routeWebSocket(url => url.pathname === "/ws", ws => {
    socket = ws;
    ws.onMessage(message => {
      const request = JSON.parse(message.toString()) as { type: string; request_id: string };
      if (request.type !== "matches.list") return;
      calls += 1;
      const completed = Math.min(calls - 1, 2);
      const matches = [{
        match_id: "1",
        status: "running",
        requested_games: 3,
        created_at: 1000,
        finished_at: null,
        players: [
          { player_id: "101", name: "Calling Station A" },
          { player_id: "102", name: "Calling Station B" },
        ],
        games: [0, 1, 2].map(index => game(index + 1, index < completed ? "completed" : "running")),
      }];
      const response = JSON.stringify({
        protocol_version: 1,
        type: "response",
        request_id: request.request_id,
        body: { matches, next_offset: null },
      });
      if (calls === 1) ws.send(response);
      else setTimeout(() => ws.send(response), 50);
    });
  });

  await page.goto("/matches");
  const row = page.locator(".match-row");
  await expect(row).toContainText("0 / 3");
  await expect(row.locator(".match-player-name strong")).toHaveText(["Calling Station A", "Calling Station B"]);
  await page.evaluate(() => { (window as unknown as { loadingAppearances: number }).loadingAppearances = 0; });

  for (let completed = 1; completed <= 2; completed += 1) {
    socket!.send(JSON.stringify({ protocol_version: 1, type: "games.changed", game_id: "1" }));
    await expect(row).toContainText(`${completed} / 3`);
  }

  const loadingAppearances = await page.evaluate(() => (window as unknown as { loadingAppearances: number }).loadingAppearances);
  expect(loadingAppearances).toBe(0);
});

test("shows every player in the match overview before any game is decided", async ({ page }) => {
  await page.routeWebSocket(url => url.pathname === "/ws", ws => {
    ws.onMessage(message => {
      const request = JSON.parse(message.toString()) as { type: string; request_id: string };
      const respond = (body: unknown) => ws.send(JSON.stringify({
        protocol_version: 1,
        type: "response",
        request_id: request.request_id,
        body,
      }));
      if (request.type === "bots.list") {
        respond({
          bots: [
            { id: "calling-station-a", name: "Calling Station A", player_id: "101", bot_type: "type-calling" },
            { id: "calling-station-b", name: "Calling Station B", player_id: "102", bot_type: "type-calling" },
          ],
        });
      } else if (request.type === "matches.get") {
        respond({
          match: {
            match_id: "1",
            status: "running",
            requested_games: 2,
            created_at: 1000,
            finished_at: null,
            players: [
              { player_id: "101", name: "Calling Station A" },
              { player_id: "102", name: "Calling Station B" },
            ],
            games: [game(1, "running"), game(2, "queued")],
          },
        });
      }
    });
  });

  await page.goto("/matches/1");
  const results = page.locator(".match-results");
  await expect(results).toContainText("0 of 2 games decided");
  const rows = results.locator(".result-row");
  await expect(rows).toHaveCount(2);
  await expect(rows.locator(".result-player strong")).toHaveText(["Calling Station A", "Calling Station B"]);
  await expect(rows.locator(".result-wins strong")).toHaveText(["0", "0"]);
  await expect(rows.locator(".bot-avatar").first()).toBeVisible();
});


test("shows every match player in the match row with the match winner first", async ({ page }) => {
  await page.routeWebSocket(url => url.pathname === "/ws", ws => {
    ws.onMessage(message => {
      const request = JSON.parse(message.toString()) as { type: string; request_id: string; payload?: Record<string, unknown> };
      const respond = (body: unknown) => ws.send(JSON.stringify({
        protocol_version: 1,
        type: "response",
        request_id: request.request_id,
        body,
      }));
      if (request.type === "bots.list") {
        respond({
          bots: [
            { id: "calling-station-a", name: "Calling Station A", player_id: "101", bot_type: "type-calling" },
            { id: "calling-station-b", name: "Calling Station B", player_id: "102", bot_type: "type-calling" },
            { id: "calling-station-c", name: "Calling Station C", player_id: "103", bot_type: "type-calling" },
          ],
        });
      } else if (request.type === "matches.list") {
        respond({
          matches: [{
            match_id: "7",
            status: "running",
            requested_games: 4,
            created_at: 1000,
            finished_at: null,
            players: [
              { player_id: "101", name: "Calling Station A" },
              { player_id: "102", name: "Calling Station B" },
              { player_id: "103", name: "Calling Station C" },
            ],
            games: [
              { ...game(1, "completed"), match_id: "7", winners: [{ player_id: "103", name: "Calling Station C" }] },
              { ...game(2, "completed"), match_id: "7", winners: [{ player_id: "101", name: "Calling Station A" }] },
              { ...game(3, "completed"), match_id: "7", winners: [{ player_id: "103", name: "Calling Station C" }] },
              { ...game(4, "running"), match_id: "7" },
            ],
          }],
          next_offset: null,
        });
      }
    });
  });

  await page.goto("/matches");
  const row = page.locator(".match-row");
  await expect(row.locator(".match-player-name strong")).toHaveText(["Calling Station C", "Calling Station A", "Calling Station B"]);
  await expect(row.locator(".match-player")).toHaveCount(3);
  await expect(row.locator(".match-player-winner")).toHaveCount(1);
  await expect(row.locator(".match-player-winner")).toContainText("Calling Station C");
  await expect(row.locator(".match-player-winner .bot-avatar")).toBeVisible();
  await expect(row.locator(".match-player-name small")).toHaveText(["2 WINS", "1 WIN", "0 WINS"]);
});
